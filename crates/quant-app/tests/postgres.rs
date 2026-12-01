use quant_app::registry::Registry;
use quant_core::identity::identity;
use serde_json::json;
use sqlx::Row;
#[tokio::test]
#[ignore = "requires KERRCO_TEST_DATABASE_URL naming a dedicated kerrco_ database"]
async fn postgres_transactions_fences_immutability_and_budgets() {
    let url = std::env::var("KERRCO_TEST_DATABASE_URL").expect("dedicated test URL");
    let r = Registry::connect(&url).await.unwrap();
    let db: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(r.pool())
        .await
        .unwrap();
    assert_eq!(db, "kerrco_quant_test");
    r.migrate().await.unwrap();
    r.migrate().await.unwrap();
    let suffix = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let dataset = json!({"source":"test","nonce":suffix});
    let did = identity("test-data", &dataset).unwrap();
    r.save_dataset(&did, &dataset).await.unwrap();
    assert!(r
        .save_dataset(&did, &json!({"tampered":true}))
        .await
        .is_err());
    assert!(
        sqlx::query("UPDATE quant.datasets SET manifest='{}'WHERE id=$1")
            .bind(&did)
            .execute(r.pool())
            .await
            .is_err()
    );
    let strategy = json!({"rule":"test","nonce":suffix});
    let sid = identity("test-strategy", &strategy).unwrap();
    r.save_strategy(&sid, &strategy).await.unwrap();
    let eid = identity("test-experiment", &(&did, &sid)).unwrap();
    r.register_experiment(&eid, &sid, &did, &json!({"test":true}))
        .await
        .unwrap();
    let aid = format!("attempt-{suffix}");
    r.start_attempt(&aid, &eid).await.unwrap();
    let good = json!({"value":1});
    r.finish_attempt(&aid, Ok(&good)).await.unwrap();
    r.finish_attempt(&aid, Ok(&good)).await.unwrap();
    assert!(r
        .finish_attempt(&aid, Ok(&json!({"value":2})))
        .await
        .is_err());
    let budget = format!("budget-{suffix}");
    r.configure_budget(&budget, 100).await.unwrap();
    let a = format!("a-{suffix}");
    let b = format!("b-{suffix}");
    let (x, y) = tokio::join!(
        r.reserve_budget(&a, &budget, 80),
        r.reserve_budget(&b, &budget, 80)
    );
    assert_ne!(x.is_ok(), y.is_ok());
    let winner = if x.is_ok() { &a } else { &b };
    r.mark_budget_unknown(winner).await.unwrap();
    assert!(r
        .reserve_budget(&format!("c-{suffix}"), &budget, 30)
        .await
        .is_err());
    r.settle_budget(winner, 70).await.unwrap();
    r.settle_budget(winner, 70).await.unwrap();
    assert!(r.settle_budget(winner, 69).await.is_err());
    let row = sqlx::query(
        "SELECT spent_microusd,reserved_microusd FROM quant.budget_accounts WHERE id=$1",
    )
    .bind(&budget)
    .fetch_one(r.pool())
    .await
    .unwrap();
    assert_eq!(row.get::<i64, _>("spent_microusd"), 70);
    assert_eq!(row.get::<i64, _>("reserved_microusd"), 0);
    let job = format!("job-{suffix}");
    r.enqueue_job(&job, "fixture", &json!({}), 2).await.unwrap();
    let (c1, c2) = tokio::join!(r.claim_job("one", 60), r.claim_job("two", 60));
    let claims = [c1.unwrap(), c2.unwrap()];
    assert_eq!(claims.iter().filter(|x| x.is_some()).count(), 1);
    let (owner, claim) = if let Some(c) = claims[0].clone() {
        ("one", c)
    } else {
        ("two", claims[1].clone().unwrap())
    };
    r.cancel_job(&job).await.unwrap();
    assert!(r.complete_job(&claim.id, owner, claim.fence).await.is_err());
    let expiry = format!("expiry-{suffix}");
    r.enqueue_job(&expiry, "fixture", &json!({}), 2)
        .await
        .unwrap();
    let first = r.claim_job("old", 60).await.unwrap().unwrap();
    sqlx::query(
        "UPDATE quant.jobs SET lease_until=clock_timestamp()-interval '1 second'WHERE id=$1",
    )
    .bind(&expiry)
    .execute(r.pool())
    .await
    .unwrap();
    let second = r.claim_job("new", 60).await.unwrap().unwrap();
    assert!(second.fence > first.fence);
    assert!(r.complete_job(&first.id, "old", first.fence).await.is_err());
    r.complete_job(&second.id, "new", second.fence)
        .await
        .unwrap();
    let states: Vec<String> =
        sqlx::query_scalar("SELECT state FROM quant.job_attempts WHERE job_id=$1 ORDER BY fence")
            .bind(&expiry)
            .fetch_all(r.pool())
            .await
            .unwrap();
    assert_eq!(states, ["expired", "completed"]);
    // Fenced result import must leave a stale attempt unaccepted.
    let feid = identity("fenced-experiment", &suffix).unwrap();
    r.register_experiment(&feid, &sid, &did, &json!({"fenced":true}))
        .await
        .unwrap();
    r.enqueue_job(&feid, "exploratory_replay", &json!({}), 2)
        .await
        .unwrap();
    let j = r.claim_job("fenced", 60).await.unwrap().unwrap();
    let fa = format!("fenced-attempt-{suffix}");
    r.start_job_attempt(&fa, &feid, "fenced", j.fence)
        .await
        .unwrap();
    r.cancel_job(&feid).await.unwrap();
    assert!(r
        .commit_job_result(&feid, "fenced", j.fence, &fa, &json!({"accepted":true}))
        .await
        .is_err());
    let state: String = sqlx::query_scalar("SELECT state FROM quant.attempts WHERE id=$1")
        .bind(&fa)
        .fetch_one(r.pool())
        .await
        .unwrap();
    assert_ne!(state, "completed");
    assert!(r
        .finish_attempt(&fa, Err("cancelled worker test"))
        .await
        .is_err());
}

#[tokio::test]
#[ignore = "requires dedicated local PostgreSQL"]
async fn expired_job_recovery_and_commit_expiry_are_atomic() {
    let url = std::env::var("KERRCO_TEST_DATABASE_URL").unwrap();
    let r = Registry::connect(&url).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT current_database()")
            .fetch_one(r.pool())
            .await
            .unwrap(),
        "kerrco_quant_test"
    );
    r.migrate().await.unwrap();
    let nonce = format!(
        "recovery-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let d = identity("recovery-data", &nonce).unwrap();
    let s = identity("recovery-strategy", &nonce).unwrap();
    r.save_dataset(&d, &json!({"nonce":nonce})).await.unwrap();
    r.save_strategy(&s, &json!({"nonce":nonce})).await.unwrap();
    let e = identity("recovery-experiment", &nonce).unwrap();
    r.register_experiment(&e, &s, &d, &json!({})).await.unwrap();
    r.enqueue_job(&e, "exploratory_replay", &json!({}), 2)
        .await
        .unwrap();
    let first = r.claim_job("recovery-old", 60).await.unwrap().unwrap();
    assert_eq!(first.id, e);
    let old = format!("old-{nonce}");
    r.start_job_attempt(&old, &e, "recovery-old", first.fence)
        .await
        .unwrap();
    assert!(r
        .finish_attempt(&old, Ok(&json!({"bypass":true})))
        .await
        .is_err());
    sqlx::query(
        "UPDATE quant.jobs SET lease_until=clock_timestamp()-interval '1 second'WHERE id=$1",
    )
    .bind(&e)
    .execute(r.pool())
    .await
    .unwrap();
    let next = r.claim_job("recovery-new", 60).await.unwrap().unwrap();
    assert_eq!(next.id, e);
    assert!(next.fence > first.fence);
    let state: String = sqlx::query_scalar("SELECT state FROM quant.attempts WHERE id=$1")
        .bind(&old)
        .fetch_one(r.pool())
        .await
        .unwrap();
    assert_eq!(state, "failed");
    assert!(r
        .commit_job_result(
            &e,
            "recovery-old",
            first.fence,
            &old,
            &json!({"stale":true})
        )
        .await
        .is_err());
    assert!(r
        .renew_job_lease(&e, "recovery-old", first.fence, 60)
        .await
        .is_err());
    let fresh = format!("fresh-{nonce}");
    r.start_job_attempt(&fresh, &e, "recovery-new", next.fence)
        .await
        .unwrap();
    // A transaction-local trigger expires the lease after the initial fence check.
    // No timing/sleep assumptions; acceptance must roll back all result changes.
    sqlx::raw_sql("CREATE OR REPLACE FUNCTION quant.test_expire_commit()RETURNS trigger LANGUAGE plpgsql AS $$BEGIN IF NEW.id LIKE 'fresh-recovery-%'AND NEW.state='completed'THEN UPDATE quant.jobs SET lease_until=clock_timestamp()-interval '1 second'WHERE id=NEW.job_id;END IF;RETURN NEW;END$$;CREATE TRIGGER test_expire_commit BEFORE UPDATE ON quant.attempts FOR EACH ROW EXECUTE FUNCTION quant.test_expire_commit();").execute(r.pool()).await.unwrap();
    let rejected = r
        .commit_job_result(&e, "recovery-new", next.fence, &fresh, &json!({"value":1}))
        .await;
    sqlx::raw_sql("DROP TRIGGER test_expire_commit ON quant.attempts;DROP FUNCTION quant.test_expire_commit();").execute(r.pool()).await.unwrap();
    assert!(rejected.is_err());
    let row = sqlx::query("SELECT state,result FROM quant.attempts WHERE id=$1")
        .bind(&fresh)
        .fetch_one(r.pool())
        .await
        .unwrap();
    assert_eq!(row.get::<String, _>("state"), "running");
    assert!(row.get::<Option<serde_json::Value>, _>("result").is_none());
    r.commit_job_result(&e, "recovery-new", next.fence, &fresh, &json!({"value":1}))
        .await
        .unwrap();
    assert!(r.cancel_job(&e).await.is_err());
}
