use anyhow::{bail, Result};
use quant_core::{
    catalog::CatalogSnapshot,
    governance::{DataRestriction, GateProposal, GateReview, RestrictionResolution},
    identity::{canonical, digest, valid_digest},
};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
#[derive(Clone)]
pub struct CatalogStore {
    pool: PgPool,
}
impl CatalogStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
    pub async fn publish(&self, catalog: &CatalogSnapshot, now: i64) -> Result<String> {
        catalog.validate(now).map_err(anyhow::Error::msg)?;
        let id = catalog.id().map_err(anyhow::Error::msg)?;
        let document = serde_json::to_value(catalog)?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(71715561298330)")
            .execute(&mut *tx)
            .await?;
        let old: Vec<Value> = sqlx::query_scalar(
            "SELECT document FROM quant.catalog_snapshots ORDER BY created_at,id",
        )
        .fetch_all(&mut *tx)
        .await?;
        for row in old {
            let earlier: CatalogSnapshot = serde_json::from_value(row)?;
            catalog
                .compatible_identity(&earlier)
                .map_err(anyhow::Error::msg)?;
        }
        sqlx::query(
            "INSERT INTO quant.catalog_snapshots(id,document,object_hash)VALUES($1,$2,$3)ON CONFLICT DO NOTHING",
        )
        .bind(&id)
        .bind(&document)
        .bind(digest(&canonical(catalog).map_err(anyhow::Error::msg)?))
        .execute(&mut *tx)
        .await?;
        let same: bool =
            sqlx::query_scalar("SELECT document=$2 FROM quant.catalog_snapshots WHERE id=$1")
                .bind(&id)
                .bind(&document)
                .fetch_one(&mut *tx)
                .await?;
        if !same {
            bail!("catalog content identity conflict");
        }
        tx.commit().await?;
        Ok(id)
    }
    pub async fn load(&self, id: &str, now: i64) -> Result<CatalogSnapshot> {
        if !valid_digest(id) {
            bail!("invalid catalog identity");
        }
        let v: Value =
            sqlx::query_scalar("SELECT document FROM quant.catalog_snapshots WHERE id=$1")
                .bind(id)
                .fetch_one(&self.pool)
                .await?;
        let c: CatalogSnapshot = serde_json::from_value(v)?;
        c.validate(now).map_err(anyhow::Error::msg)?;
        if c.id().map_err(anyhow::Error::msg)? != id {
            bail!("catalog identity differs from retained content");
        }
        Ok(c)
    }
    pub async fn load_object(&self, hash: &str, now: i64) -> Result<CatalogSnapshot> {
        if !valid_digest(hash) {
            bail!("invalid catalog object hash");
        }
        let id: String =
            sqlx::query_scalar("SELECT id FROM quant.catalog_snapshots WHERE object_hash=$1")
                .bind(hash)
                .fetch_one(&self.pool)
                .await?;
        let catalog = self.load(&id, now).await?;
        if digest(&canonical(&catalog).map_err(anyhow::Error::msg)?) != hash {
            bail!("catalog object binding mismatch");
        }
        Ok(catalog)
    }
    pub async fn list(&self) -> Result<Vec<Value>> {
        Ok(sqlx::query_scalar(
            "SELECT to_jsonb(c) FROM quant_public.catalog c ORDER BY created_at DESC,id LIMIT 250",
        )
        .fetch_all(&self.pool)
        .await?)
    }
    pub async fn propose(&self, p: &GateProposal) -> Result<String> {
        p.validate().map_err(anyhow::Error::msg)?;
        let id = p.id().map_err(anyhow::Error::msg)?;
        let value = serde_json::to_value(p)?;
        let scope = serde_json::to_value(&p.scope)?.as_str().unwrap().to_owned();
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO quant.gate_proposals(id,phase,scope,definition)VALUES($1,$2,$3,$4)ON CONFLICT DO NOTHING").bind(&id).bind(i32::from(p.phase)).bind(scope).bind(&value).execute(&mut *tx).await?;
        let same: bool =
            sqlx::query_scalar("SELECT definition=$2 FROM quant.gate_proposals WHERE id=$1")
                .bind(&id)
                .bind(value)
                .fetch_one(&mut *tx)
                .await?;
        if !same {
            bail!("gate proposal identity conflict");
        }
        tx.commit().await?;
        Ok(id)
    }
    pub async fn review(&self, r: &GateReview) -> Result<String> {
        r.validate().map_err(anyhow::Error::msg)?;
        let id = r.id().map_err(anyhow::Error::msg)?;
        sqlx::query("SELECT quant.review_phase_gate($1,$2,$3)")
            .bind(&id)
            .bind(&r.proposal_id)
            .bind(serde_json::to_value(r)?)
            .execute(&self.pool)
            .await?;
        Ok(id)
    }
    pub async fn restrict(&self, r: &DataRestriction) -> Result<String> {
        r.validate().map_err(anyhow::Error::msg)?;
        let id = r.id().map_err(anyhow::Error::msg)?;
        let document = serde_json::to_value(r)?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO quant.data_restrictions(restriction_id,subject_id,reason,blocking,document)VALUES($1,$2,$3,$4,$5)ON CONFLICT DO NOTHING").bind(&id).bind(&r.subject_id).bind(&r.reason).bind(r.blocking).bind(&document).execute(&mut *tx).await?;
        let same: bool = sqlx::query_scalar(
            "SELECT document=$2 FROM quant.data_restrictions WHERE restriction_id=$1",
        )
        .bind(&id)
        .bind(document)
        .fetch_one(&mut *tx)
        .await?;
        if !same {
            bail!("restriction identity conflict");
        }
        tx.commit().await?;
        Ok(id)
    }
    pub async fn resolve_restriction(&self, r: &RestrictionResolution) -> Result<String> {
        r.validate().map_err(anyhow::Error::msg)?;
        let id = r.id().map_err(anyhow::Error::msg)?;
        sqlx::query("SELECT quant.resolve_restriction($1,$2,$3)")
            .bind(&id)
            .bind(&r.restriction_id)
            .bind(serde_json::to_value(r)?)
            .execute(&self.pool)
            .await?;
        Ok(id)
    }
    pub async fn active_restrictions(&self, subject: Option<&str>) -> Result<Vec<Value>> {
        if subject.is_some_and(|s| !valid_digest(s)) {
            bail!("invalid restriction subject");
        }
        Ok(sqlx::query_scalar("SELECT to_jsonb(r) FROM quant_public.active_restrictions r WHERE $1::text IS NULL OR subject_id=$1 ORDER BY created_at,restriction_id LIMIT 1000").bind(subject).fetch_all(&self.pool).await?)
    }
    pub async fn gates(&self) -> Result<Value> {
        let rows:Vec<Value>=sqlx::query_scalar("SELECT to_jsonb(p) FROM quant_public.phase_gates p ORDER BY phase,created_at,id LIMIT 1000").fetch_all(&self.pool).await?;
        let user: String = sqlx::query_scalar("SELECT session_user::text")
            .fetch_one(&self.pool)
            .await?;
        Ok(
            json!({"schema":"phase-readiness-report/1","actor":user,"proposals":rows,"scientific_acceptance_inferred":false,"capital_authority_inferred":false,"live_enabled":false}),
        )
    }
    pub async fn assert_unrestricted(&self, subjects: &[String]) -> Result<()> {
        if subjects.len() > 256 || subjects.iter().any(|s| !valid_digest(s)) {
            bail!("invalid restriction dependency set");
        }
        let blocked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quant_public.active_restrictions WHERE blocking AND subject_id=ANY($1))").bind(subjects).fetch_one(&self.pool).await?;
        if blocked {
            bail!("active blocking data restriction; dependent new risk is denied");
        }
        Ok(())
    }
    pub async fn review_context(&self, id: &str) -> Result<Value> {
        let row =
            sqlx::query("SELECT actor::text,definition FROM quant.gate_proposals WHERE id=$1")
                .bind(id)
                .fetch_one(&self.pool)
                .await?;
        Ok(
            json!({"id":id,"author":row.get::<String,_>("actor"),"definition":row.get::<Value,_>("definition"),"self_review_forbidden":true}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "requires dedicated KERRCO_TEST_DATABASE_URL"]
    async fn postgres_catalog_identity_and_independent_gate_authority() {
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").expect("dedicated test URL");
        let registry = crate::registry::Registry::connect(&url).await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, String>("SELECT current_database()")
                .fetch_one(registry.pool())
                .await
                .unwrap(),
            "kerrco_quant_test"
        );
        registry.migrate().await.unwrap();
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
            .to_string();
        let store = CatalogStore::new(registry.pool().clone());
        let c:CatalogSnapshot=serde_json::from_value(json!({"schema":"instrument-catalog/1","observed_at":100,"known_at":100,"availability_basis":"synthetic_fixture","source_reference":nonce,"license":{"source":"synthetic","reference":"owned fixture","permitted_use":"tests","storage_permitted":true,"research_permitted":true,"ai_use_permitted":true,"redistribution_permitted":true,"expires_at":null},"instruments":[{"permanent_id":format!("fixture:{nonce}"),"kind":"equity","currency":"USD","venue":"TEST","listing_start":1,"listing_end":null,"symbols":[{"symbol":"SYN","valid_from":1,"valid_until":null,"known_at":100}],"lot_size":1,"tick_size":"0.01","multiplier":"1","expiry":null,"factors":[],"evidence_hashes":["a".repeat(64)]}]})).unwrap();
        let id = store.publish(&c, 200).await.unwrap();
        assert_eq!(store.publish(&c, 200).await.unwrap(), id);
        let raw = digest(&canonical(&c).unwrap());
        assert_eq!(
            store.load_object(&raw, 200).await.unwrap().id().unwrap(),
            id
        );
        let mut changed = c.clone();
        changed.instruments[0].kind = quant_core::catalog::InstrumentKind::Etf;
        assert!(store.publish(&changed, 200).await.is_err());
        let restriction = DataRestriction {
            schema: "data-restriction/1".into(),
            subject_id: raw.clone(),
            kind: "quality".into(),
            reason: "synthetic contamination test".into(),
            blocking: true,
            evidence_hash: "b".repeat(64),
        };
        let rid = store.restrict(&restriction).await.unwrap();
        assert!(store
            .assert_unrestricted(std::slice::from_ref(&raw))
            .await
            .is_err());
        sqlx::raw_sql("DO $$BEGIN IF NOT EXISTS(SELECT 1 FROM pg_roles WHERE rolname='kerrco_validation_operator')THEN CREATE ROLE kerrco_validation_operator LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION NOBYPASSRLS;END IF;END$$;GRANT USAGE ON SCHEMA quant TO kerrco_validation_operator;GRANT EXECUTE ON FUNCTION quant.review_phase_gate(text,text,jsonb),quant.resolve_restriction(text,text,jsonb)TO kerrco_validation_operator;").execute(registry.pool()).await.unwrap();
        let operator_url = url.replacen("kerrco_admin@", "kerrco_validation_operator@", 1);
        assert_ne!(operator_url, url);
        let operator = crate::registry::Registry::connect(&operator_url)
            .await
            .unwrap();
        let independent = CatalogStore::new(operator.pool().clone());
        let resolution = RestrictionResolution {
            schema: "restriction-resolution/1".into(),
            restriction_id: rid,
            evidence_hash: "c".repeat(64),
            reason: "synthetic independent repair evidence".into(),
        };
        assert!(store.resolve_restriction(&resolution).await.is_err());
        independent.resolve_restriction(&resolution).await.unwrap();
        independent.resolve_restriction(&resolution).await.unwrap();
        store.assert_unrestricted(&[raw]).await.unwrap();
        let mut p = GateProposal {
            schema: "phase-gate-proposal/1".into(),
            phase: 3,
            component: format!("synthetic software {nonce}"),
            scope: quant_core::governance::AcceptanceScope::Software,
            build_digest: "d".repeat(64),
            evidence: vec!["e".repeat(64)],
            dependencies: vec![],
            limitations: vec!["No scientific/capital approval".into()],
        };
        let pid = store.propose(&p).await.unwrap();
        let mut review = GateReview {
            schema: "phase-gate-review/1".into(),
            proposal_id: pid,
            outcome: quant_core::governance::ReviewOutcome::Approved,
            evidence_hash: "f".repeat(64),
            review_reference: "synthetic software check".into(),
            rationale: "actual independent database login".into(),
        };
        assert!(store.review(&review).await.is_err());
        let (a, b) = tokio::join!(independent.review(&review), independent.review(&review));
        assert_eq!(a.unwrap(), b.unwrap());
        p.scope = quant_core::governance::AcceptanceScope::Scientific;
        review.proposal_id = store.propose(&p).await.unwrap();
        assert!(independent.review(&review).await.is_err());
        review.outcome = quant_core::governance::ReviewOutcome::Inconclusive;
        independent.review(&review).await.unwrap();
        assert!(
            sqlx::query("UPDATE quant.catalog_snapshots SET document=document WHERE id=$1")
                .bind(id)
                .execute(registry.pool())
                .await
                .is_err()
        );
    }
}
