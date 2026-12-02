#![forbid(unsafe_code)]
mod action_service;
mod actions;
mod alpaca_broker;
mod catalog_cli;
mod credentials;
mod evidence_cli;
mod execution_cli;
mod external_sources;
mod feeds;
mod market_stream;
mod model_adapters;
mod observed_cli;
mod orchestration_cli;
mod paper_recovery;
mod paper_stream;
mod portfolio_cli;
mod prospective_cli;
mod research_sources;
mod research_sources_cli;
mod service;
mod store;
mod validation_cli;
mod web;
use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use quant_core::{
    data::{parse_date, Bar, DatasetInput, Frequency, LicenseDeclaration},
    simulation::ExecutionConfig,
    strategy::{Condition, Expr, Strategy, Unit},
};
use serde_json::json;
use service::Service;
use std::{net::IpAddr, path::PathBuf};
use store::{read_bounded, Store};
#[derive(Parser)]
#[command(
    name = "kerrco",
    version,
    about = "Deterministic quantitative research and separately authorized execution"
)]
struct Args {
    #[arg(long, default_value = ".runtime/state")]
    state_dir: PathBuf,
    #[arg(long)]
    database_url: Option<String>,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Prospective {
        #[command(subcommand)]
        command: prospective_cli::Command,
    },
    PaperStream {
        #[command(subcommand)]
        command: paper_stream::Command,
    },
    ResearchSources {
        #[command(subcommand)]
        command: research_sources_cli::Command,
    },
    Observed {
        #[command(subcommand)]
        command: observed_cli::Command,
    },
    FeedStream {
        #[command(subcommand)]
        command: market_stream::Command,
    },
    Orchestration {
        #[command(subcommand)]
        command: orchestration_cli::Command,
    },
    Execution {
        #[command(subcommand)]
        command: execution_cli::Command,
    },
    Evidence {
        #[command(subcommand)]
        command: evidence_cli::Command,
    },
    Catalog {
        #[command(subcommand)]
        command: catalog_cli::Command,
    },
    ActionPrepare {
        #[arg(long)]
        acquisition: String,
        #[arg(long)]
        dataset: String,
    },
    ActionReview {
        #[arg(long)]
        proposal: PathBuf,
        #[arg(long)]
        review: PathBuf,
        #[arg(long, default_value = "/research-state")]
        research_state: PathBuf,
    },
    Portfolio {
        #[command(subcommand)]
        command: portfolio_cli::Command,
    },
    Validation {
        #[command(subcommand)]
        command: validation_cli::Command,
    },
    FeedAcquire {
        request: PathBuf,
    },
    FeedRegister {
        request: PathBuf,
    },
    FeedAudit {
        #[arg(long)]
        acquisition: String,
    },
    Stats {
        #[arg(long)]
        input: PathBuf,
    },
    AuditData {
        #[arg(long)]
        dataset: String,
        #[arg(long)]
        calendar: PathBuf,
    },
    Source {
        input: PathBuf,
    },
    Hypothesis {
        input: PathBuf,
    },
    Search {
        #[arg(default_value = "")]
        query: String,
    },
    Report,
    InitDb,
    Status,
    Import {
        input: PathBuf,
    },
    Verify {
        dataset: String,
    },
    Replay {
        #[arg(long)]
        dataset: String,
        #[arg(long)]
        strategy: PathBuf,
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        actions: Option<String>,
    },
    Queue {
        #[arg(long)]
        dataset: String,
        #[arg(long)]
        strategies: PathBuf,
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        actions: Option<String>,
    },
    Worker {
        #[arg(long, default_value = "local-research-worker")]
        name: String,
        #[arg(long, default_value_t = 10)]
        max_jobs: usize,
        #[arg(long)]
        watch: bool,
    },
    Cancel {
        job: String,
    },
    RecoverAttempt {
        attempt: String,
        #[arg(long)]
        reason: String,
    },
    WalkForward {
        #[arg(long)]
        dataset: String,
        #[arg(long)]
        candidate: PathBuf,
        #[arg(long)]
        baseline: PathBuf,
        #[arg(long, default_value_t = 40)]
        train_sessions: usize,
        #[arg(long, default_value_t = 20)]
        test_sessions: usize,
        #[arg(long, default_value_t = 20)]
        step_sessions: usize,
        #[arg(long, default_value_t = 0)]
        gap_sessions: usize,
        #[arg(long)]
        rolling: bool,
    },
    Diagnose {
        #[arg(long)]
        dataset: String,
        #[arg(long)]
        candidate: PathBuf,
        #[arg(long)]
        baseline: PathBuf,
        #[arg(long, default_value_t = 0.6)]
        split: f64,
    },
    Research {
        #[arg(long)]
        dataset: String,
        #[arg(long, default_value = "5,10,20")]
        windows: String,
        #[arg(long, default_value_t = 10)]
        max_trials: usize,
        #[arg(long)]
        actions: Option<String>,
    },
    Serve {
        #[arg(long, default_value = "127.0.0.1")]
        host: IpAddr,
        #[arg(long, default_value_t = 8787)]
        port: u16,
    },
    Fixture {
        #[arg(long, default_value = "tests/fixtures/reference-dataset.json")]
        output: PathBuf,
    },
    Backup {
        destination: PathBuf,
    },
    VerifyBackup {
        source: PathBuf,
    },
}
fn constant(v: &str) -> Expr {
    Expr::Constant {
        value: v.into(),
        unit: Unit::Ratio,
    }
}
fn reference(name: &str, symbols: Vec<String>, window: Option<usize>) -> Strategy {
    let signal = if let Some(window) = window {
        Condition::Gt {
            left: Expr::Close {
                symbol: symbols[0].clone(),
                lag: 0,
            },
            right: Expr::Sma {
                symbol: symbols[0].clone(),
                window,
            },
        }
    } else {
        Condition::Gt {
            left: constant("1"),
            right: constant("0"),
        }
    };
    Strategy {
        schema: "strategy/1".into(),
        name: name.into(),
        frequency: Frequency::Daily,
        universe: symbols,
        signal,
        on_true_bps: 5000,
        on_false_bps: 0,
        max_holding_bars: None,
    }
}
fn fixture(path: &std::path::Path) -> Result<()> {
    if path.exists() {
        bail!("refusing to overwrite fixture; choose a new output")
    };
    let mut bars = vec![];
    let start = parse_date("2024-01-02").map_err(anyhow::Error::msg)?;
    for day in 0..80i64 {
        let date = day_date(day);
        for (s, base) in [("SPY", 100i64), ("IEF", 50i64)] {
            let price = base + (day * 7 % 13) - 6;
            let open = start + day * 86400 + 14 * 3600 + 30 * 60;
            bars.push(Bar {
                symbol: s.into(),
                session: date.clone(),
                start: open,
                end: open + 6 * 3600 + 30 * 60,
                available_at: open + 6 * 3600 + 30 * 60 + 60,
                open: price.to_string(),
                high: (price + 2).to_string(),
                low: (price - 2).to_string(),
                close: (price + if day % 3 == 0 { 1 } else { -1 }).to_string(),
                volume: 1_000_000,
            });
        }
    }
    let input = DatasetInput {
        schema: "dataset-input/1".into(),
        frequency: Frequency::Daily,
        availability_basis: "synthetic_fixture".into(),
        corporate_action_basis: "synthetic_no_actions".into(),
        price_adjustment: "unadjusted".into(),
        calendar_reference:
            "synthetic-daily-calendar/1; weekends intentionally included; not exchange history"
                .into(),
        license: LicenseDeclaration {
            source: "Kerrco deterministic synthetic fixture".into(),
            reference: "repository fixture generation; no external market data".into(),
            permitted_use: "software correctness testing only".into(),
            storage_permitted: true,
            research_permitted: true,
            ai_use_permitted: true,
            redistribution_permitted: true,
            expires_at: None,
        },
        bars,
    };
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?
    };
    std::fs::write(path, serde_json::to_vec_pretty(&input)?)?;
    let parent = path.parent().unwrap();
    for (name, window) in [("buy-hold.json", None), ("trend.json", Some(5))] {
        let p = parent.join(name);
        if !p.exists() {
            std::fs::write(
                p,
                serde_json::to_vec_pretty(&reference(
                    name,
                    vec!["SPY".into(), "IEF".into()],
                    window,
                ))?,
            )?;
        }
    }
    println!("{}", json!({"fixture":path,"synthetic":true,"rows":160}));
    Ok(())
}
fn day_date(day: i64) -> String {
    let mut d = day + 2;
    let (mut month, mut year) = (1, 2024);
    for n in [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if d <= n {
            return format!("{year:04}-{month:02}-{d:02}");
        }
        d -= n;
        month += 1;
    }
    year += 1;
    format!("{year:04}-01-{d:02}")
}
fn config(path: Option<PathBuf>) -> Result<ExecutionConfig> {
    match path {
        Some(p) => store::json(&read_bounded(&p)?),
        None => Ok(ExecutionConfig::default()),
    }
}
#[tokio::main]
async fn main() {
    if let Err(e) = execute().await {
        eprintln!("kerrco: {e:#}");
        std::process::exit(1)
    }
}
async fn execute() -> Result<()> {
    let args = Args::parse();
    if let Command::ActionReview {
        proposal,
        review,
        research_state,
    } = &args.command
    {
        let url = args
            .database_url
            .clone()
            .or_else(|| std::env::var("KERRCO_DATABASE_URL").ok())
            .ok_or_else(|| anyhow::anyhow!("configure the protected operator connection"))?;
        let registry = quant_app::registry::Registry::connect(&url).await?;
        let public_store = Store::open_readonly(research_state)?;
        let proposal: actions::ActionProposal = store::json(&read_bounded(proposal)?)?;
        let review: actions::ReviewAttestation = store::json(&read_bounded(review)?)?;
        let evidence = actions::review(registry.pool(), &public_store, &proposal, &review).await?;
        println!(
            "{}",
            json!({"action_evidence":evidence.id()?,"action_stream":evidence.stream.id().map_err(anyhow::Error::msg)?,"dataset":evidence.proposal.dataset_id,"coverage_basis":evidence.attestation.coverage_basis,"captured_actions":evidence.stream.events.len(),"qualified":false,"live_eligible":false})
        );
        return Ok(());
    }
    if let Command::Portfolio {
        command: portfolio_cli::Command::Allocate { input },
    } = &args.command
    {
        let request: quant_core::portfolio::AllocationRequest = store::json(&read_bounded(input)?)?;
        let proposal = quant_core::portfolio::allocate(&request).map_err(anyhow::Error::msg)?;
        println!("{}", serde_json::to_string_pretty(&proposal)?);
        return Ok(());
    }
    if let Command::Fixture { output } = &args.command {
        return fixture(output);
    }
    if let Command::VerifyBackup { source } = &args.command {
        Store::verify_backup(source)?;
        println!("backup checksums verified");
        return Ok(());
    }
    if let Command::Validation { command } = args.command {
        let url = args
            .database_url
            .or_else(|| std::env::var("KERRCO_DATABASE_URL").ok());
        println!(
            "{}",
            serde_json::to_string_pretty(&validation_cli::execute(command, url).await?)?
        );
        return Ok(());
    }
    if let Command::Stats { input } = &args.command {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Bootstrap {
            seed: u64,
            replicates: usize,
            expected_block_length: f64,
        }
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            returns: Vec<f64>,
            benchmark_sharpe: f64,
            p_values: Vec<f64>,
            bootstrap: Bootstrap,
        }
        use quant_core::statistics as st;
        let r: Request = store::json(&read_bounded(input)?)?;
        if !r.benchmark_sharpe.is_finite() {
            bail!("nonfinite reference");
        }
        let summary = st::summarize(&r.returns).map_err(anyhow::Error::msg)?;
        let bootstrap_means = st::stationary_bootstrap_means(
            &r.returns,
            r.bootstrap.replicates,
            r.bootstrap.expected_block_length,
            r.bootstrap.seed,
        )
        .map_err(anyhow::Error::msg)?;
        println!(
            "{}",
            json!({"schema":"statistics-diagnostic/1","summary":{"mean":summary.mean,"sample_sd":summary.volatility,"skewness":summary.skewness,"pearson_kurtosis":summary.kurtosis,"max_drawdown":summary.max_drawdown},"psr":st::probabilistic_sharpe(&r.returns,r.benchmark_sharpe).ok(),"holm":st::holm(&r.p_values,0.05).map_err(anyhow::Error::msg)?,"bh":st::benjamini_hochberg(&r.p_values,0.05).map_err(anyhow::Error::msg)?,"by":st::benjamini_yekutieli(&r.p_values,0.05).map_err(anyhow::Error::msg)?,"bootstrap_means":bootstrap_means,"qualified":false,"live":false})
        );
        return Ok(());
    }
    let store = if matches!(
        &args.command,
        Command::Serve { .. } | Command::FeedAudit { .. }
    ) {
        Store::open_readonly(&args.state_dir)?
    } else {
        Store::open(&args.state_dir)?
    };
    if let Command::Backup { destination } = &args.command {
        store.backup(destination)?;
        println!("artifact backup complete; database backup is a separate required step");
        return Ok(());
    }
    let url=args.database_url.or_else(||std::env::var("KERRCO_DATABASE_URL").ok()).ok_or_else(||anyhow::anyhow!("set KERRCO_DATABASE_URL to the dedicated local kerrco_ database, or use scripts/kerrco-local"))?;
    let s = Service::new(store, &url).await?;
    match args.command {
        Command::Prospective { command } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&prospective_cli::execute(command, &s).await?)?
            );
        }
        Command::PaperStream { command } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&paper_stream::execute(command, &s).await?)?
            );
        }
        Command::ResearchSources { command } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&research_sources_cli::execute(command, &s).await?)?
            );
        }
        Command::Observed { command } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&observed_cli::execute(command, &s).await?)?
            );
        }
        Command::FeedStream { command } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&market_stream::execute(command, &s).await?)?
            );
        }
        Command::Orchestration { command } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&orchestration_cli::execute(command, &s).await?)?
            );
        }
        Command::Execution { command } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&execution_cli::execute(command, &s).await?)?
            );
        }
        Command::Evidence { command } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&evidence_cli::execute(command, &s).await?)?
            );
        }
        Command::Catalog { command } => {
            println!(
                "{}",
                serde_json::to_string_pretty(&catalog_cli::execute(command, &s).await?)?
            );
        }
        Command::FeedAudit { acquisition } => {
            let report =
                feeds::verify_normalization(s.registry.pool(), &s.store, &acquisition).await?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Command::ActionPrepare {
            acquisition,
            dataset,
        } => {
            let proposal =
                actions::prepare(s.registry.pool(), &s.store, &acquisition, &dataset).await?;
            let bytes = quant_core::identity::canonical(&proposal).map_err(anyhow::Error::msg)?;
            let hash = s.store.publish(&bytes)?;
            s.store.index("reports", &hash, &bytes)?;
            println!(
                "{}",
                json!({"proposal_id":proposal.id()?,"proposal_hash":hash,"dataset":dataset,"captured_actions":proposal.events.len(),"outside_scope_actions":proposal.outside_scope.len(),"blockers":proposal.blockers,"reviewed":false,"qualified":false})
            );
        }
        Command::FeedRegister { request } => {
            let request: feeds::FeedRequest = store::json(&read_bounded(&request)?)?;
            println!(
                "{}",
                json!({"acquisition":feeds::register(s.registry.pool(),&request).await?,"state":"registered","provider_requests":0})
            );
        }
        Command::Portfolio { command } => println!(
            "{}",
            serde_json::to_string_pretty(&portfolio_cli::execute(command, &s).await?)?
        ),
        Command::FeedAcquire { request } => {
            let request: feeds::FeedRequest = store::json(&read_bounded(&request)?)?;
            request.validate(store::now())?;
            let credentials = match request.provider {
                feeds::Provider::Alpaca => credentials::alpaca()?,
                feeds::Provider::Massive => credentials::massive()?,
            };
            let mut transport = feeds::HttpsTransport::new(credentials)?;
            let output =
                feeds::acquire(s.registry.pool(), &s.store, &request, &mut transport).await?;
            let input = feeds::input(&s.store, &output)?;
            let dataset = s
                .import(&quant_core::identity::canonical(&input).map_err(anyhow::Error::msg)?)
                .await?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({"dataset":dataset,"acquisition":output}))?
            );
        }
        Command::AuditData { dataset, calendar } => {
            let raw = read_bounded(&calendar)?;
            let calendar: quant_core::calendar::Calendar = store::json(&raw)?;
            let (manifest, bars) = s.store.dataset(&dataset)?;
            let calendar_hash = s.store.publish(&raw)?;
            let coverage = calendar
                .coverage(&bars, manifest.frequency, store::now())
                .map_err(anyhow::Error::msg)?;
            let report = json!({"schema":"data-audit/1","dataset":dataset,"calendar_hash":calendar_hash,"coverage":coverage,"qualified":false});
            let hash = s
                .store
                .publish(&quant_core::identity::canonical(&report).map_err(anyhow::Error::msg)?)?;
            s.store.index(
                "reports",
                &hash,
                &quant_core::identity::canonical(&report).map_err(anyhow::Error::msg)?,
            )?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Command::Source { input } => {
            let source = store::json(&read_bounded(&input)?)?;
            println!("{}", json!({"source":s.register_source(&source).await?}));
        }
        Command::Hypothesis { input } => {
            let hypothesis = store::json(&read_bounded(&input)?)?;
            println!("{}", s.register_hypothesis(&hypothesis).await?);
        }
        Command::Search { query } => println!(
            "{}",
            serde_json::to_string_pretty(&s.registry.knowledge(&query).await?)?
        ),
        Command::Report => println!(
            "{}",
            serde_json::to_string_pretty(&s.operator_report().await?)?
        ),
        Command::InitDb => {
            s.registry.migrate().await?;
            println!("research schema migrated; live capital authorization remains separate")
        }
        Command::Status => println!(
            "{}",
            serde_json::to_string_pretty(&s.registry.dashboard().await?)?
        ),
        Command::Import { input } => {
            let id = s.import(&read_bounded(&input)?).await?;
            println!("{}", json!({"dataset":id}))
        }
        Command::Verify { dataset } => {
            let (m, b) = s.store.dataset(&dataset)?;
            println!(
                "{}",
                json!({"dataset":dataset,"rows":b.len(),"verified":true,"basis":m.availability_basis})
            )
        }
        Command::Replay {
            dataset,
            strategy,
            config: p,
            actions,
        } => {
            let strategy = store::json(&read_bounded(&strategy)?)?;
            let config = config(p)?;
            let result = match actions {
                Some(evidence) => {
                    s.replay_actions(&dataset, &strategy, &config, &evidence)
                        .await?
                }
                None => s.replay(&dataset, &strategy, &config).await?,
            };
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::Queue {
            dataset,
            strategies,
            config: p,
            actions,
        } => {
            let strategies: Vec<Strategy> = store::json(&read_bounded(&strategies)?)?;
            let config = config(p)?;
            let jobs = match actions {
                Some(evidence) => {
                    s.queue_actions(&dataset, &strategies, &config, &evidence)
                        .await?
                }
                None => s.queue(&dataset, &strategies, &config).await?,
            };
            println!("{}", json!({"registered_jobs":jobs}));
        }
        Command::Worker {
            name,
            max_jobs,
            watch,
        } => {
            if max_jobs == 0 || max_jobs > 10000 {
                bail!("max-jobs must be 1..10000")
            };
            let mut completed = 0;
            let mut failed = 0;
            loop {
                match s.worker_once(&name).await {
                    Ok(Some(v)) => {
                        println!("{v}");
                        completed += 1
                    }
                    Ok(None) if watch => {
                        tokio::select! {_=tokio::signal::ctrl_c()=>break,_=tokio::time::sleep(std::time::Duration::from_secs(2))=>{}}
                    }
                    Ok(None) => break,
                    Err(e) => {
                        eprintln!("retained failed job: {e}");
                        failed += 1;
                        completed += 1
                    }
                }
                if completed >= max_jobs {
                    break;
                }
            }
            if failed > 0 {
                bail!("{failed} job(s) failed; all attempts retained");
            }
        }
        Command::Cancel { job } => {
            s.registry.cancel_job(&job).await?;
            println!("job cancelled; stale completion will be rejected")
        }
        Command::RecoverAttempt { attempt, reason } => {
            if reason.trim().is_empty() {
                bail!("recovery reason required")
            };
            s.registry.finish_attempt(&attempt, Err(&reason)).await?;
            println!("failed attempt retained; retry may be registered")
        }
        Command::WalkForward {
            dataset,
            candidate,
            baseline,
            train_sessions,
            test_sessions,
            step_sessions,
            gap_sessions,
            rolling,
        } => {
            let candidate = store::json(&read_bounded(&candidate)?)?;
            let baseline = store::json(&read_bounded(&baseline)?)?;
            let schedule = quant_core::validation::WalkForwardSchedule {
                initial_train_sessions: train_sessions,
                test_sessions,
                step_sessions,
                gap_sessions,
                rolling,
                max_folds: 32,
            };
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &s.walk_forward(
                        &dataset,
                        &candidate,
                        &baseline,
                        &ExecutionConfig::default(),
                        &schedule
                    )
                    .await?
                )?
            );
        }
        Command::Diagnose {
            dataset,
            candidate,
            baseline,
            split,
        } => {
            let c = store::json(&read_bounded(&candidate)?)?;
            let b = store::json(&read_bounded(&baseline)?)?;
            let report = s
                .validation_report(&dataset, &b, &c, &ExecutionConfig::default(), split)
                .await?;
            println!("{}", serde_json::to_string_pretty(&report)?)
        }
        Command::Research {
            dataset,
            windows,
            max_trials,
            actions,
        } => {
            let (m, _) = s.store.dataset(&dataset)?;
            let mut variants = vec![];
            for w in windows.split(',') {
                let n: usize = w.parse()?;
                if n == 0 || n > 10000 {
                    bail!("window outside 1..10000")
                };
                variants.push(reference(
                    &format!("registered trend window {n}"),
                    m.symbols.clone(),
                    Some(n),
                ));
            }
            if variants.len() > max_trials || max_trials > 1000 {
                bail!("research trial budget exceeded")
            };
            let hypothesis=quant_core::research::Hypothesis {
                schema:"hypothesis/1".into(),title:"Registered reference trend family; unproven".into(),
                mechanism:"Speculative persistence of price trends; costs and mean reversion may invalidate it.".into(),
                speculation:"No source evidence or alpha conclusion. This bounded template tests research machinery.".into(),citations:vec![],
                required_data:vec![format!("unadjusted OHLCV dataset {dataset}; action evidence {actions:?}; missing evidence requires an explicitly action-free dataset")],expected_holding_period:"daily".into(),
                applicable_regimes:vec!["unmeasured".into()],expected_transaction_frequency:"measure in frozen replay".into(),
                failure_conditions:vec!["No net advantage over a predeclared baseline".into(),"Fragility to costs or parameter neighborhood".into()],
                experimental_design:format!("Freeze all windows [{windows}] before execution on dataset {dataset}; exploratory diagnostics only, no promotion."),parents:vec![]
            };
            let hypothesis_receipt = s.register_hypothesis(&hypothesis).await?;
            let hid = hypothesis_receipt["hypothesis"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("hypothesis identity missing"))?;
            let jobs = match actions {
                Some(evidence) => {
                    s.queue_actions(&dataset, &variants, &ExecutionConfig::default(), &evidence)
                        .await?
                }
                None => {
                    s.queue(&dataset, &variants, &ExecutionConfig::default())
                        .await?
                }
            };
            println!(
                "{}",
                json!({"hypothesis":hid,"registered_trials":jobs,"provider":"deterministic_template","alpha_claim":false})
            )
        }
        Command::Serve { host, port } => {
            if !host.is_loopback() {
                bail!("operator UI must bind loopback")
            };
            let listener = tokio::net::TcpListener::bind((host, port)).await?;
            eprintln!(
                "Kerrco operator UI: http://{} (read only, live disabled)",
                listener.local_addr()?
            );
            axum::serve(listener, web::router(s))
                .with_graceful_shutdown(async {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await?;
        }
        Command::Stats { .. }
        | Command::Fixture { .. }
        | Command::Backup { .. }
        | Command::Validation { .. }
        | Command::ActionReview { .. }
        | Command::VerifyBackup { .. } => {
            unreachable!()
        }
    }
    Ok(())
}
