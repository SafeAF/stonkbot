use crate::{
    service::Service,
    store::{json, now, read_bounded, Store},
};
use anyhow::{bail, Result};
use clap::Subcommand;
use quant_app::catalog::CatalogStore;
use quant_core::{
    catalog::CatalogSnapshot,
    governance::{DataRestriction, GateProposal, GateReview, RestrictionResolution},
    identity::canonical,
};
use serde_json::{json as j, Value};
use std::path::PathBuf;
#[derive(Subcommand)]
pub enum Command {
    Import {
        input: PathBuf,
    },
    List,
    Resolve {
        #[arg(long)]
        catalog: String,
        #[arg(long)]
        symbol: String,
        #[arg(long)]
        event_at: i64,
        #[arg(long)]
        knowledge_at: i64,
    },
    Factors {
        #[arg(long)]
        catalog: String,
        #[arg(long)]
        instrument: String,
        #[arg(long)]
        event_at: i64,
        #[arg(long)]
        knowledge_at: i64,
    },
    Evidence {
        input: PathBuf,
    },
    Propose {
        input: PathBuf,
    },
    Review {
        input: PathBuf,
        #[arg(long, default_value = "/research-state")]
        evidence_state: PathBuf,
    },
    Context {
        id: String,
    },
    Gates,
    Restrict {
        input: PathBuf,
    },
    ResolveRestriction {
        input: PathBuf,
        #[arg(long, default_value = "/research-state")]
        evidence_state: PathBuf,
    },
    Restrictions {
        #[arg(long)]
        subject: Option<String>,
    },
}
pub async fn execute(command: Command, s: &Service) -> Result<Value> {
    let registry = CatalogStore::new(s.registry.pool().clone());
    match command {
        Command::Import { input } => {
            let c: CatalogSnapshot = json(&read_bounded(&input)?)?;
            c.validate(now()).map_err(anyhow::Error::msg)?;
            let bytes = canonical(&c).map_err(anyhow::Error::msg)?;
            let hash = s.store.publish(&bytes)?;
            let id = registry.publish(&c, now()).await?;
            Ok(
                j!({"catalog":id,"object_hash":hash,"instruments":c.instruments.len(),"availability_basis":c.availability_basis,"qualified":false,"live_eligible":false}),
            )
        }
        Command::List => Ok(j!({"catalogs":registry.list().await?})),
        Command::Resolve {
            catalog,
            symbol,
            event_at,
            knowledge_at,
        } => {
            let c = registry.load(&catalog, now()).await?;
            let i = c
                .resolve(&symbol, event_at, knowledge_at, now())
                .map_err(anyhow::Error::msg)?;
            Ok(j!({"catalog":catalog,"instrument":i,"qualified":false,"live_eligible":false}))
        }
        Command::Factors {
            catalog,
            instrument,
            event_at,
            knowledge_at,
        } => {
            let c = registry.load(&catalog, now()).await?;
            let factors = c
                .factors_at(&instrument, event_at, knowledge_at, now())
                .map_err(anyhow::Error::msg)?;
            Ok(j!({"catalog":catalog,"instrument":instrument,"factors":factors,"qualified":false}))
        }
        Command::Evidence { input } => {
            let value: Value = json(&read_bounded(&input)?)?;
            let bytes = canonical(&value).map_err(anyhow::Error::msg)?;
            let id = s.store.publish(&bytes)?;
            Ok(j!({"evidence_hash":id,"qualification_granted":false}))
        }
        Command::Propose { input } => {
            let p: GateProposal = json(&read_bounded(&input)?)?;
            if p.build_digest != s.build_digest {
                bail!("proposal must bind the actually loaded executable");
            }
            for hash in &p.evidence {
                s.store.object(hash)?;
            }
            let id = registry.propose(&p).await?;
            Ok(j!({"proposal":id,"acceptance":"pending","live_enabled":false}))
        }
        Command::Review {
            input,
            evidence_state,
        } => {
            let r: GateReview = json(&read_bounded(&input)?)?;
            Store::open_readonly(&evidence_state)?.object(&r.evidence_hash)?;
            let id = registry.review(&r).await?;
            Ok(
                j!({"review":id,"scientific_or_capital_acceptance_inferred":false,"live_enabled":false}),
            )
        }
        Command::Context { id } => registry.review_context(&id).await,
        Command::Gates => registry.gates().await,
        Command::Restrict { input } => {
            let r: DataRestriction = json(&read_bounded(&input)?)?;
            s.store.object(&r.evidence_hash)?;
            let id = registry.restrict(&r).await?;
            Ok(j!({"restriction":id,"blocking":r.blocking,"live_enabled":false}))
        }
        Command::ResolveRestriction {
            input,
            evidence_state,
        } => {
            let r: RestrictionResolution = json(&read_bounded(&input)?)?;
            Store::open_readonly(&evidence_state)?.object(&r.evidence_hash)?;
            let id = registry.resolve_restriction(&r).await?;
            Ok(j!({"resolution":id,"live_enabled":false}))
        }
        Command::Restrictions { subject } => {
            Ok(j!({"active_restrictions":registry.active_restrictions(subject.as_deref()).await?}))
        }
    }
}
