//! Durable internal-paper portfolio event log. Every load rebuilds all prior
//! events and checks hashes; the current head is a cache, never evidence alone.
use anyhow::{bail, Context, Result};
use quant_core::identity::{identity, valid_digest};
use quant_core::portfolio::{Portfolio, PortfolioEvent, PortfolioPolicy};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgPool, Postgres, Row, Transaction};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortfolioDefinition {
    pub schema: String,
    pub name: String,
    #[serde(with = "quant_core::ledger::wire")]
    pub initial_cash: i128,
    pub policy: PortfolioPolicy,
}
impl PortfolioDefinition {
    pub fn id(&self) -> Result<String> {
        if self.schema != "internal-paper-portfolio/1"
            || self.name.trim().is_empty()
            || self.name.len() > 256
            || self.name.chars().any(char::is_control)
        {
            bail!("invalid internal-paper portfolio definition");
        }
        Portfolio::new(self.initial_cash, self.policy.clone()).map_err(anyhow::Error::msg)?;
        identity("internal-paper-portfolio/1", self).map_err(anyhow::Error::msg)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortfolioReceipt {
    pub portfolio_id: String,
    pub event_id: String,
    pub version: i64,
    pub event_hash: String,
    pub previous_snapshot_hash: String,
    pub snapshot_hash: String,
}
impl PortfolioReceipt {
    pub fn id(&self) -> Result<String> {
        identity("internal-paper-portfolio-receipt/1", self).map_err(anyhow::Error::msg)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortfolioView {
    pub id: String,
    pub definition: PortfolioDefinition,
    pub version: i64,
    pub snapshot_hash: String,
    pub portfolio: Portfolio,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PortfolioSummary {
    pub id: String,
    pub name: String,
    pub version: i64,
    pub snapshot_hash: String,
    pub halted: bool,
    pub environment: String,
    pub live_eligible: bool,
}
#[derive(Clone)]
pub struct PortfolioStore {
    pool: PgPool,
}
fn snapshot_hash(portfolio: &Portfolio) -> Result<String> {
    identity("internal-paper-portfolio-snapshot/1", portfolio).map_err(anyhow::Error::msg)
}
fn bounded_event(event: &PortfolioEvent) -> Result<Value> {
    let value = serde_json::to_value(event)?;
    if serde_json::to_vec(&value)?.len() > 1_048_576 {
        bail!("portfolio event exceeds resource bound");
    }
    Ok(value)
}
impl PortfolioStore {
    /// The caller must supply the verified dedicated research database pool.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
    pub async fn create(&self, definition: PortfolioDefinition) -> Result<PortfolioView> {
        let mut tx = self.pool.begin().await?;
        let view = Self::create_locked(&mut tx, definition).await?;
        tx.commit().await?;
        Ok(view)
    }
    pub(crate) async fn create_locked(
        tx: &mut Transaction<'_, Postgres>,
        definition: PortfolioDefinition,
    ) -> Result<PortfolioView> {
        let id = definition.id()?;
        let portfolio = Portfolio::new(definition.initial_cash, definition.policy.clone())
            .map_err(anyhow::Error::msg)?;
        let hash = snapshot_hash(&portfolio)?;
        let value = serde_json::to_value(&definition)?;
        if serde_json::to_vec(&value)?.len() > 16_384 {
            bail!("portfolio definition resource bound");
        }
        let database: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&mut **tx)
            .await?;
        if !database.starts_with("kerrco_") {
            bail!("portfolio database identity must begin kerrco_");
        }
        let inserted = sqlx::query("INSERT INTO quant.portfolio_definitions(id,definition) VALUES($1,$2) ON CONFLICT DO NOTHING")
            .bind(&id).bind(&value).execute(&mut **tx).await?.rows_affected();
        let exact: bool =
            sqlx::query_scalar("SELECT definition=$2 FROM quant.portfolio_definitions WHERE id=$1")
                .bind(&id)
                .bind(&value)
                .fetch_one(&mut **tx)
                .await?;
        if !exact {
            bail!("immutable portfolio definition content mismatch");
        }
        if inserted == 1 {
            sqlx::query("INSERT INTO quant.portfolio_heads(portfolio_id,version,snapshot_hash,snapshot)VALUES($1,0,$2,$3)")
                .bind(&id).bind(&hash).bind(serde_json::to_value(&portfolio)?).execute(&mut **tx).await?;
            sqlx::query("INSERT INTO quant.audit(action,entity_id,detail)VALUES('internal_paper_portfolio_created',$1,$2)")
                .bind(&id).bind(json!({"snapshot_hash":hash,"live_eligible":false})).execute(&mut **tx).await?;
        }
        let view = Self::load_locked(tx, &id, true).await?;
        Ok(view)
    }
    pub async fn load(&self, id: &str) -> Result<PortfolioView> {
        if !valid_digest(id) {
            bail!("invalid portfolio identity");
        }
        let mut tx = self.pool.begin().await?;
        // Share lock prevents a head advance while event history is checked.
        let view = Self::load_locked(&mut tx, id, false).await?;
        tx.commit().await?;
        Ok(view)
    }
    pub(crate) async fn load_locked(
        tx: &mut Transaction<'_, Postgres>,
        id: &str,
        exclusive: bool,
    ) -> Result<PortfolioView> {
        let statement = if exclusive {
            "SELECT d.definition,h.version,h.snapshot_hash,h.snapshot FROM quant.portfolio_heads h JOIN quant.portfolio_definitions d ON d.id=h.portfolio_id WHERE h.portfolio_id=$1 FOR UPDATE OF h"
        } else {
            "SELECT d.definition,h.version,h.snapshot_hash,h.snapshot FROM quant.portfolio_heads h JOIN quant.portfolio_definitions d ON d.id=h.portfolio_id WHERE h.portfolio_id=$1 FOR SHARE OF h"
        };
        let head = sqlx::query(statement)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .context("unknown portfolio")?;
        let definition: PortfolioDefinition = serde_json::from_value(head.try_get("definition")?)?;
        if definition.id()? != id {
            bail!("portfolio definition identity mismatch");
        }
        let version: i64 = head.try_get("version")?;
        if !(0..=20_000).contains(&version) {
            bail!("portfolio history resource bound");
        }
        let stored_hash: String = head.try_get("snapshot_hash")?;
        let stored: Portfolio = serde_json::from_value(head.try_get("snapshot")?)?;
        stored.validate().map_err(anyhow::Error::msg)?;
        let mut portfolio = Portfolio::new(definition.initial_cash, definition.policy.clone())
            .map_err(anyhow::Error::msg)?;
        let rows=sqlx::query("SELECT version,event_id,event,event_hash,previous_snapshot_hash,snapshot_hash,receipt_id FROM quant.portfolio_events WHERE portfolio_id=$1 ORDER BY version LIMIT 20001")
            .bind(id).fetch_all(&mut **tx).await?;
        if rows.len() != version as usize {
            bail!("portfolio history/head version mismatch");
        }
        let mut hash = snapshot_hash(&portfolio)?;
        for (index, row) in rows.iter().enumerate() {
            let v: i64 = row.try_get("version")?;
            let event_id: String = row.try_get("event_id")?;
            let event: PortfolioEvent = serde_json::from_value(row.try_get("event")?)?;
            let event_hash =
                identity("internal-paper-portfolio-event/1", &event).map_err(anyhow::Error::msg)?;
            if v != (index + 1) as i64
                || row.try_get::<String, _>("event_hash")? != event_hash
                || row.try_get::<String, _>("previous_snapshot_hash")? != hash
            {
                bail!("portfolio event chain mismatch");
            }
            // `apply` validates the entire prefix and preserves atomic invariant checks.
            portfolio
                .apply(&event_id, event)
                .map_err(anyhow::Error::msg)?;
            let next_hash = snapshot_hash(&portfolio)?;
            let receipt = PortfolioReceipt {
                portfolio_id: id.into(),
                event_id,
                version: v,
                event_hash,
                previous_snapshot_hash: hash,
                snapshot_hash: next_hash.clone(),
            };
            if row.try_get::<String, _>("snapshot_hash")? != next_hash
                || row.try_get::<String, _>("receipt_id")? != receipt.id()?
            {
                bail!("portfolio immutable receipt mismatch");
            }
            hash = next_hash;
        }
        if portfolio != stored || hash != stored_hash {
            bail!("portfolio cached head differs from immutable replay");
        }
        Ok(PortfolioView {
            id: id.into(),
            definition,
            version,
            snapshot_hash: hash,
            portfolio,
        })
    }
    pub async fn apply(
        &self,
        id: &str,
        expected_version: i64,
        event_id: &str,
        event: PortfolioEvent,
    ) -> Result<PortfolioReceipt> {
        let mut tx = self.pool.begin().await?;
        let receipt = Self::apply_locked(&mut tx, id, expected_version, event_id, event).await?;
        tx.commit().await?;
        Ok(receipt)
    }
    pub(crate) async fn apply_locked(
        tx: &mut Transaction<'_, Postgres>,
        id: &str,
        expected_version: i64,
        event_id: &str,
        event: PortfolioEvent,
    ) -> Result<PortfolioReceipt> {
        if !valid_digest(id)
            || !(0..20_000).contains(&expected_version)
            || event_id.is_empty()
            || event_id.len() > 128
        {
            bail!("invalid portfolio apply identity/version");
        }
        let value = bounded_event(&event)?;
        let event_hash =
            identity("internal-paper-portfolio-event/1", &event).map_err(anyhow::Error::msg)?;
        let view = Self::load_locked(tx, id, true).await?;
        // Exact retry is checked after locking, before CAS: concurrent identical
        // requests return one immutable receipt even if the head has advanced.
        let old=sqlx::query("SELECT version,event,event_hash,previous_snapshot_hash,snapshot_hash,receipt_id FROM quant.portfolio_events WHERE portfolio_id=$1 AND event_id=$2")
            .bind(id).bind(event_id).fetch_optional(&mut **tx).await?;
        if let Some(old) = old {
            let old_value: Value = old.try_get("event")?;
            if old_value != value || old.try_get::<String, _>("event_hash")? != event_hash {
                bail!("conflicting portfolio event identity");
            }
            let receipt = PortfolioReceipt {
                portfolio_id: id.into(),
                event_id: event_id.into(),
                version: old.try_get("version")?,
                event_hash,
                previous_snapshot_hash: old.try_get("previous_snapshot_hash")?,
                snapshot_hash: old.try_get("snapshot_hash")?,
            };
            if receipt.id()? != old.try_get::<String, _>("receipt_id")? {
                bail!("portfolio retry receipt identity mismatch");
            }
            return Ok(receipt);
        }
        if expected_version != view.version {
            bail!(
                "portfolio version conflict: expected {expected_version}, current {}",
                view.version
            );
        }
        let mut portfolio = view.portfolio;
        portfolio
            .apply(event_id, event)
            .map_err(anyhow::Error::msg)?;
        portfolio.validate().map_err(anyhow::Error::msg)?;
        let hash = snapshot_hash(&portfolio)?;
        let snapshot = serde_json::to_value(&portfolio)?;
        if serde_json::to_vec(&snapshot)?.len() > 67_108_864 {
            bail!("portfolio snapshot resource bound");
        }
        let receipt = PortfolioReceipt {
            portfolio_id: id.into(),
            event_id: event_id.into(),
            version: view.version + 1,
            event_hash,
            previous_snapshot_hash: view.snapshot_hash,
            snapshot_hash: hash,
        };
        sqlx::query("INSERT INTO quant.portfolio_events(portfolio_id,version,event_id,event,event_hash,previous_snapshot_hash,snapshot_hash,receipt_id)VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(id).bind(receipt.version).bind(event_id).bind(value).bind(&receipt.event_hash).bind(&receipt.previous_snapshot_hash).bind(&receipt.snapshot_hash).bind(receipt.id()?).execute(&mut **tx).await?;
        let updated=sqlx::query("UPDATE quant.portfolio_heads SET version=$2,snapshot_hash=$3,snapshot=$4,updated_at=clock_timestamp() WHERE portfolio_id=$1 AND version=$5")
            .bind(id).bind(receipt.version).bind(&receipt.snapshot_hash).bind(snapshot).bind(view.version).execute(&mut **tx).await?.rows_affected();
        if updated != 1 {
            bail!("portfolio compare-and-swap failed");
        }
        sqlx::query("INSERT INTO quant.audit(action,entity_id,detail)VALUES('internal_paper_portfolio_event',$1,$2)")
            .bind(id).bind(serde_json::to_value(&receipt)?).execute(&mut **tx).await?;
        Ok(receipt)
    }
    pub async fn list(&self, limit: i64) -> Result<Vec<PortfolioSummary>> {
        if !(1..=100).contains(&limit) {
            bail!("portfolio list limit must be 1..100");
        }
        let ids:Vec<String>=sqlx::query_scalar("SELECT portfolio_id FROM quant.portfolio_heads ORDER BY updated_at DESC,portfolio_id LIMIT $1").bind(limit).fetch_all(&self.pool).await?;
        let mut result = vec![];
        for id in ids {
            let p = self.load(&id).await?;
            result.push(PortfolioSummary {
                id: p.id,
                name: p.definition.name,
                version: p.version,
                snapshot_hash: p.snapshot_hash,
                halted: p.portfolio.halted,
                environment: "internal_paper".into(),
                live_eligible: false,
            });
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "requires dedicated KERRCO_TEST_DATABASE_URL and migration 0007"]
    async fn postgres_portfolio_cas_idempotence_immutable_replay() {
        let url = std::env::var("KERRCO_TEST_DATABASE_URL").expect("dedicated test URL");
        let registry = crate::registry::Registry::connect(&url).await.unwrap();
        let db: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(registry.pool())
            .await
            .unwrap();
        assert_eq!(db, "kerrco_quant_test");
        registry.migrate().await.unwrap();
        let store = PortfolioStore::new(registry.pool().clone());
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let definition = PortfolioDefinition {
            schema: "internal-paper-portfolio/1".into(),
            name: format!("portfolio-proof-{suffix}"),
            initial_cash: 100_000_000,
            policy: PortfolioPolicy::default(),
        };
        let p = store.create(definition.clone()).await.unwrap();
        assert_eq!(p.version, 0);
        assert_eq!(store.create(definition).await.unwrap(), p);
        let event = PortfolioEvent::CreateSleeve {
            sleeve: "strategy-a".into(),
            capital_ceiling: 50_000_000,
        };
        let (a, b) = tokio::join!(
            store.apply(&p.id, 0, "create-a", event.clone()),
            store.apply(&p.id, 0, "create-a", event.clone())
        );
        assert_eq!(a.unwrap(), b.unwrap());
        assert_eq!(store.load(&p.id).await.unwrap().version, 1);
        assert!(store
            .apply(
                &p.id,
                1,
                "create-a",
                PortfolioEvent::CreateSleeve {
                    sleeve: "different".into(),
                    capital_ceiling: 1
                }
            )
            .await
            .is_err());
        let one = PortfolioEvent::AllocateCapital {
            sleeve: "strategy-a".into(),
            amount: 20_000_000,
        };
        let two = PortfolioEvent::CreateSleeve {
            sleeve: "strategy-b".into(),
            capital_ceiling: 20_000_000,
        };
        let (a, b) = tokio::join!(
            store.apply(&p.id, 1, "allocate-a", one),
            store.apply(&p.id, 1, "create-b", two)
        );
        assert_ne!(a.is_ok(), b.is_ok());
        let loaded = store.load(&p.id).await.unwrap();
        assert_eq!(loaded.version, 2);
        loaded.portfolio.validate().unwrap();
        assert_eq!(
            store
                .apply(&p.id, 0, "create-a", event)
                .await
                .unwrap()
                .version,
            1
        );
        assert!(
            sqlx::query("UPDATE quant.portfolio_events SET event='{}' WHERE portfolio_id=$1")
                .bind(&p.id)
                .execute(registry.pool())
                .await
                .is_err()
        );
        assert!(
            sqlx::query("DELETE FROM quant.portfolio_events WHERE portfolio_id=$1")
                .bind(&p.id)
                .execute(registry.pool())
                .await
                .is_err()
        );
        assert!(sqlx::query(
            "UPDATE quant.portfolio_heads SET version=version+1 WHERE portfolio_id=$1"
        )
        .bind(&p.id)
        .execute(registry.pool())
        .await
        .is_err());
        // Even a privileged head tamper with unchanged version is rejected by its trigger.
        assert!(sqlx::query(
            "UPDATE quant.portfolio_heads SET snapshot='{}' WHERE portfolio_id=$1"
        )
        .bind(&p.id)
        .execute(registry.pool())
        .await
        .is_err());
        assert!(store.list(100).await.unwrap().iter().any(|s| s.id == p.id));
    }
}
