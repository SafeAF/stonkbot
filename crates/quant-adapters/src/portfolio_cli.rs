use crate::{
    service::Service,
    store::{self, read_bounded},
};
use anyhow::Result;
use clap::Subcommand;
use quant_app::portfolio::{PortfolioDefinition, PortfolioStore};
use quant_core::portfolio::{self, AllocationRequest, ExposureMap, ObservedMark, PortfolioEvent};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
#[derive(Subcommand)]
pub enum Command {
    Create {
        input: PathBuf,
    },
    Show {
        id: String,
    },
    List,
    Apply {
        id: String,
        #[arg(long)]
        expected_version: i64,
        #[arg(long)]
        event_id: String,
        input: PathBuf,
    },
    Plan {
        id: String,
    },
    Allocate {
        input: PathBuf,
    },
    Risk {
        id: String,
        input: PathBuf,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RiskRequest {
    marks: BTreeMap<String, ObservedMark>,
    at: i64,
    mappings: Vec<ExposureMap>,
    mapping_max_age: i64,
    shocks_bps: BTreeMap<String, i32>,
}
fn load<T: serde::de::DeserializeOwned>(input: &Path) -> Result<T> {
    store::json(&read_bounded(input)?)
}
pub async fn execute(command: Command, s: &Service) -> Result<Value> {
    let portfolios = PortfolioStore::new(s.registry.pool().clone());
    Ok(match command {
        Command::Create { input } => serde_json::to_value(
            portfolios
                .create(load::<PortfolioDefinition>(&input)?)
                .await?,
        )?,
        Command::Show { id } => serde_json::to_value(portfolios.load(&id).await?)?,
        Command::List => serde_json::to_value(portfolios.list(100).await?)?,
        Command::Apply {
            id,
            expected_version,
            event_id,
            input,
        } => serde_json::to_value(
            portfolios
                .apply(
                    &id,
                    expected_version,
                    &event_id,
                    load::<PortfolioEvent>(&input)?,
                )
                .await?,
        )?,
        Command::Plan { id } => {
            let view = portfolios.load(&id).await?;
            json!({"portfolio_id":id,"version":view.version,"snapshot_hash":view.snapshot_hash,"demands":view.portfolio.unsubmitted_demands().map_err(anyhow::Error::msg)?,"reserved_cash":view.portfolio.reserved_cash().map_err(anyhow::Error::msg)?.to_string(),"environment":"internal_paper","live_eligible":false})
        }
        Command::Allocate { input } => serde_json::to_value(
            portfolio::allocate(&load::<AllocationRequest>(&input)?).map_err(anyhow::Error::msg)?,
        )?,
        Command::Risk { id, input } => {
            let request = load::<RiskRequest>(&input)?;
            let view = portfolios.load(&id).await?;
            json!({"portfolio_id":id,"version":view.version,"snapshot_hash":view.snapshot_hash,"risk":view.portfolio.risk_snapshot(&request.marks,request.at,&request.mappings,request.mapping_max_age,&request.shocks_bps).map_err(anyhow::Error::msg)?,"environment":"internal_paper","live_eligible":false})
        }
    })
}
