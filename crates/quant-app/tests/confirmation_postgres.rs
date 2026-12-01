//! Real privilege/fence tests; never substitute a mocked database for this gate.
use quant_app::registry::Registry;
use quant_app::validation::{FamilyDefinition, PrivatePartition, ROLE_GRANTS_SQL};
use quant_core::confirmation::{ConfirmationPolicy, FrozenCandidate, FrozenConfirmation};
use quant_core::identity::identity;
use serde_json::{json, Value};
use sqlx::{Connection, PgConnection};

async fn as_actor(c: &mut PgConnection, role: &str) {
    // Test-only administrative identity switch, using a literal allowlist. No
    // runtime identity is granted SET SESSION AUTHORIZATION or role membership.
    assert!(matches!(
        role,
        "kerrco_admin"
            | "kerrco_research"
            | "kerrco_validation_operator"
            | "kerrco_validator"
            | "kerrco_web"
    ));
    sqlx::query("RESET SESSION AUTHORIZATION")
        .execute(&mut *c)
        .await
        .unwrap();
    sqlx::query(&format!("SET SESSION AUTHORIZATION {role}"))
        .execute(c)
        .await
        .unwrap();
}
async fn call2(c: &mut PgConnection, sql: &str, id: &str, v: &Value) {
    sqlx::query(sql).bind(id).bind(v).execute(c).await.unwrap();
}
fn h(tag: &str, nonce: &str) -> String {
    identity("confirmation-test", &(tag, nonce)).unwrap()
}

#[tokio::test]
#[ignore = "requires administrative KERRCO_TEST_DATABASE_URL in dedicated disposable test database"]
async fn protected_disclosure_identity_alias_crash_cancellation_and_report_fences() {
    let url = std::env::var("KERRCO_TEST_DATABASE_URL").unwrap();
    let registry = Registry::connect(&url).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT current_database()")
            .fetch_one(registry.pool())
            .await
            .unwrap(),
        "kerrco_quant_test"
    );
    registry.migrate().await.unwrap();
    let mut c = PgConnection::connect(&url).await.unwrap();
    sqlx::raw_sql("DO $$DECLARE r text;BEGIN FOREACH r IN ARRAY ARRAY['kerrco_research','kerrco_web','kerrco_validation_operator','kerrco_validator']LOOP IF NOT EXISTS(SELECT 1 FROM pg_roles WHERE rolname=r)THEN EXECUTE format('CREATE ROLE %I LOGIN NOSUPERUSER NOCREATEROLE NOCREATEDB NOREPLICATION',r);END IF;END LOOP;END$$;")
        .execute(&mut c).await.unwrap();
    sqlx::raw_sql(ROLE_GRANTS_SQL)
        .execute(&mut c)
        .await
        .unwrap();
    let nonce = format!("{}-{:?}", std::process::id(), std::time::SystemTime::now());
    let policy = ConfirmationPolicy {
        schema: "finite-family-confirmation/1".into(),
        estimand: "mean paired net return".into(),
        sampling_interval: "daily".into(),
        benchmark_id: h("benchmark", &nonce),
        minimum_effect: 0.001,
        family_wise_error: 0.05,
        confidence: 0.95,
        minimum_observations: 20,
        maximum_candidates: 1,
        bootstrap_replicates: 99,
        expected_block_length: 3.,
        seed: 7,
        assumptions: "fixture scope only".into(),
        block_length_justification: "frozen fixture".into(),
        calibration_evidence_id: None,
        disclosure_schema: "coarse-confirmation/1".into(),
    };
    let policy_id = policy.id().unwrap();
    as_actor(&mut c, "kerrco_research").await;
    call2(
        &mut c,
        "SELECT quant_validation.propose_policy($1,$2)",
        &policy_id,
        &json!(policy),
    )
    .await;
    assert!(sqlx::query("SELECT quant_validation.approve_policy($1,$2)")
        .bind(&policy_id)
        .bind(h("review", &nonce))
        .execute(&mut c)
        .await
        .is_err());
    assert!(
        sqlx::query("SELECT * FROM quant_validation_private.partitions")
            .execute(&mut c)
            .await
            .is_err()
    );
    assert!(sqlx::query("SET ROLE kerrco_validator")
        .execute(&mut c)
        .await
        .is_err());
    as_actor(&mut c, "kerrco_web").await;
    assert!(sqlx::query("SELECT quant_validation.status($1)")
        .bind(h("unknown", &nonce))
        .execute(&mut c)
        .await
        .is_err());
    let mut completed: Option<Value> = None;
    let cohort = h("cohort-shared-across-aliases", &nonce);
    let mut first_family = None;
    let mut retained_requests = std::collections::BTreeMap::new();
    let mut retained_families = std::collections::BTreeMap::new();
    let mut first_historical_report = None;
    for i in 0..5 {
        let family = FamilyDefinition {
            schema: "confirmation-family/1".into(),
            trial_manifest_id: h(&format!("trials-{i}"), &nonce),
            external_history_id: h("external", &nonce),
            related_family_ids: if i == 4 {
                vec![first_family.clone().unwrap()]
            } else {
                vec![]
            },
            information_family_description: format!("fixture family {i} {nonce}"),
        };
        let fid = family.id().unwrap();
        retained_families.insert(i, fid.clone());
        if i == 0 {
            first_family = Some(fid.clone());
        }
        let partition = PrivatePartition {
            schema: "private-confirmation-partition/1".into(),
            cohort_id: if i < 2 {
                cohort.clone()
            } else {
                h(&format!("cohort-{i}"), &nonce)
            },
            source_snapshot_id: h(&format!("data-{i}"), &nonce),
            previous_exposure_attestation:
                "synthetic fixture is already public; operational denial test only".into(),
            private_payload: json!({"private_marker":"must_never_reach_research","fixture":i}),
        };
        let pid = partition.id().unwrap();
        as_actor(&mut c, "kerrco_validation_operator").await;
        call2(
            &mut c,
            "SELECT quant_validation.register_family($1,$2)",
            &fid,
            &json!(family),
        )
        .await;
        sqlx::query("SELECT quant_validation.register_partition($1,$2,$3)")
            .bind(&pid)
            .bind(&partition.cohort_id)
            .bind(json!(partition))
            .execute(&mut c)
            .await
            .unwrap();
        sqlx::query("SELECT quant_validation.approve_policy($1,$2)")
            .bind(&policy_id)
            .bind(h("review", &nonce))
            .execute(&mut c)
            .await
            .unwrap();
        let request = FrozenConfirmation {
            schema: "frozen-confirmation/1".into(),
            family_id: fid,
            partition_id: pid,
            policy_id: policy_id.clone(),
            runner_id: h("runner", &nonce),
            complete_program_identity: None,
            search_manifest_id: family.trial_manifest_id,
            declared_external_history_id: family.external_history_id,
            candidates: vec![FrozenCandidate {
                candidate_id: h("candidate", &nonce),
                strategy_id: h("strategy", &nonce),
                execution_id: h("execution", &nonce),
            }],
        };
        let rid = request.id().unwrap();
        retained_requests.insert(i, (rid.clone(), request.clone()));
        as_actor(&mut c, "kerrco_research").await;
        call2(
            &mut c,
            "SELECT quant_validation.submit($1,$2)",
            &rid,
            &json!(request),
        )
        .await;
        as_actor(&mut c, "kerrco_validation_operator").await;
        sqlx::query("SELECT quant_validation.approve_request($1,$2)")
            .bind(&rid)
            .bind(h("candidate-review", &nonce))
            .execute(&mut c)
            .await
            .unwrap();
        as_actor(&mut c, "kerrco_validator").await;
        assert!(
            sqlx::query("SELECT quant_validation.preflight_runner($1,$2)")
                .bind(&rid)
                .bind(h("wrong-installed-runner", &nonce))
                .execute(&mut c)
                .await
                .is_err()
        );
        let preflight_status: Value = sqlx::query_scalar("SELECT quant_validation.status($1)")
            .bind(&rid)
            .fetch_one(&mut c)
            .await
            .unwrap();
        assert_eq!(preflight_status["state"], "awaiting_disclosure");
        sqlx::query("SELECT quant_validation.preflight_runner($1,$2)")
            .bind(&rid)
            .bind(&request.runner_id)
            .execute(&mut c)
            .await
            .unwrap();
        let reserve = sqlx::query_scalar::<_, Value>("SELECT quant_validation.reserve($1,900)")
            .bind(&rid)
            .fetch_one(&mut c)
            .await;
        if i == 1 || i == 4 {
            assert!(
                reserve.is_err(),
                "new partition/name/family cannot reset overlapping cohort or declared lineage"
            );
            continue;
        }
        let reservation = reserve.unwrap();
        assert!(reservation.get("private_payload").is_none());
        assert!(sqlx::query("SELECT quant_validation.read_reserved($1,2)")
            .bind(&rid)
            .execute(&mut c)
            .await
            .is_err());
        if i == 2 {
            // A crash before even reading is spent. No reset or identical retry.
            assert!(sqlx::query("SELECT quant_validation.reserve($1,900)")
                .bind(&rid)
                .execute(&mut c)
                .await
                .is_err());
            continue;
        }
        let secret: Value = sqlx::query_scalar("SELECT quant_validation.read_reserved($1,1)")
            .bind(&rid)
            .fetch_one(&mut c)
            .await
            .unwrap();
        assert_eq!(
            secret["private_payload"]["private_payload"]["private_marker"],
            "must_never_reach_research"
        );
        assert!(sqlx::query("SELECT quant_validation.read_reserved($1,1)")
            .bind(&rid)
            .execute(&mut c)
            .await
            .is_err());
        let report = json!({"schema":"confirmation-report/1","request_id":rid,"policy_id":policy_id,
            "runner_id":request.runner_id,"outcome":"INCONCLUSIVE","qualified_for_bounded_research_claim":false,
            "calibration_qualified":false,"live_eligible":false,"reason":"operational test only; calibration unmeasured",
            "diagnostics":[{"private_marker":"private_precision"}]});
        if i == 3 {
            as_actor(&mut c, "kerrco_validation_operator").await;
            sqlx::query("SELECT quant_validation.cancel($1,'operator cancellation')")
                .bind(&rid)
                .execute(&mut c)
                .await
                .unwrap();
            as_actor(&mut c, "kerrco_validator").await;
            assert!(
                sqlx::query("SELECT quant_validation.finish_reserved($1,1,$2)")
                    .bind(&rid)
                    .bind(report)
                    .execute(&mut c)
                    .await
                    .is_err()
            );
            continue;
        }
        let mut forged_qualification = report.clone();
        forged_qualification["outcome"] = json!("QUALIFIED_FOR_BOUNDED_RESEARCH_CLAIM");
        forged_qualification["qualified_for_bounded_research_claim"] = json!(true);
        forged_qualification["calibration_qualified"] = json!(true);
        assert!(
            sqlx::query("SELECT quant_validation.finish_reserved($1,1,$2)")
                .bind(&rid)
                .bind(forged_qualification)
                .execute(&mut c)
                .await
                .is_err(),
            "validator JSON cannot manufacture missing independent calibration approval"
        );
        let coarse: Value = sqlx::query_scalar("SELECT quant_validation.finish_reserved($1,1,$2)")
            .bind(&rid)
            .bind(&report)
            .fetch_one(&mut c)
            .await
            .unwrap();
        assert!(coarse["historical_report"].get("diagnostics").is_none());
        assert_eq!(coarse["current_review"]["review_required"], false);
        first_historical_report = Some(coarse["historical_report"].clone());
        let repeat: Value = sqlx::query_scalar("SELECT quant_validation.finish_reserved($1,1,$2)")
            .bind(&rid)
            .bind(&report)
            .fetch_one(&mut c)
            .await
            .unwrap();
        assert_eq!(coarse, repeat);
        let mut changed = report;
        changed["reason"] = json!("changed");
        assert!(
            sqlx::query("SELECT quant_validation.finish_reserved($1,1,$2)")
                .bind(&rid)
                .bind(changed)
                .execute(&mut c)
                .await
                .is_err()
        );
        let retry: Value = sqlx::query_scalar("SELECT quant_validation.reserve($1,900)")
            .bind(&rid)
            .fetch_one(&mut c)
            .await
            .unwrap();
        assert_eq!(retry["report"], coarse);
        as_actor(&mut c, "kerrco_research").await;
        let status: Value = sqlx::query_scalar("SELECT quant_validation.status($1)")
            .bind(&rid)
            .fetch_one(&mut c)
            .await
            .unwrap();
        assert_eq!(status["report"], coarse);
        assert!(!status.to_string().contains("private_marker"));
        completed = Some(coarse);
    }
    assert!(completed.is_some());
    // A later operator disclosure connects one completed and one previously
    // reserved/crashed family. Preserve the immutable report while holding its
    // current interpretation; the old exact cache cannot hide the new context.
    let mut related = vec![retained_families[&0].clone(), retained_families[&2].clone()];
    related.sort();
    let bridge = FamilyDefinition {
        schema: "confirmation-family/1".into(),
        trial_manifest_id: h("late-bridge-trials", &nonce),
        external_history_id: h("late-external", &nonce),
        related_family_ids: related,
        information_family_description: format!("late synthetic lineage review {nonce}"),
    };
    as_actor(&mut c, "kerrco_validation_operator").await;
    call2(
        &mut c,
        "SELECT quant_validation.register_family($1,$2)",
        &bridge.id().unwrap(),
        &json!(bridge),
    )
    .await;
    as_actor(&mut c, "kerrco_research").await;
    let first_id = &retained_requests[&0].0;
    let held: Value = sqlx::query_scalar("SELECT quant_validation.status($1)")
        .bind(first_id)
        .fetch_one(&mut c)
        .await
        .unwrap();
    assert_eq!(
        held["report"]["historical_report"],
        first_historical_report.unwrap()
    );
    assert_eq!(held["report"]["current_review"]["review_required"], true);
    assert_eq!(
        held["report"]["current_review"]["effective_qualified_for_bounded_research_claim"],
        false
    );
    as_actor(&mut c, "kerrco_validator").await;
    let held_cache: Value = sqlx::query_scalar("SELECT quant_validation.reserve($1,900)")
        .bind(first_id)
        .fetch_one(&mut c)
        .await
        .unwrap();
    assert_eq!(held_cache["report"], held["report"]);
    let (uncompleted_id, uncompleted_request) = &retained_requests[&2];
    sqlx::query("SELECT quant_validation.read_reserved($1,1)")
        .bind(uncompleted_id)
        .execute(&mut c)
        .await
        .unwrap();
    let would_qualify = json!({"schema":"confirmation-report/1","request_id":uncompleted_id,
        "policy_id":uncompleted_request.policy_id,"runner_id":uncompleted_request.runner_id,
        "outcome":"QUALIFIED_FOR_BOUNDED_RESEARCH_CLAIM","qualified_for_bounded_research_claim":true,
        "calibration_qualified":true,"live_eligible":false,"reason":"negative review hold test"});
    let rejected = sqlx::query("SELECT quant_validation.finish_reserved($1,1,$2)")
        .bind(uncompleted_id)
        .bind(would_qualify)
        .execute(&mut c)
        .await
        .unwrap_err();
    assert!(rejected
        .to_string()
        .contains("current information-family review hold"));
    assert!(
        sqlx::query("SELECT quant_validation_private.reserve_core_before_review($1,900)")
            .bind(first_id)
            .execute(&mut c)
            .await
            .is_err()
    );
    as_actor(&mut c, "kerrco_admin").await;
}
