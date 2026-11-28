//! Carpathum Grid server: ingests AIS, Sentinel-1, GPSJam and Kinéis data,
//! tells jamming victims from liars, and serves every app through one API.

mod classifier;
mod config;
mod linker;
mod pipeline;
mod radar;
mod reports;
mod tasks;

use std::{
    path::PathBuf,
    sync::{atomic::AtomicI64, Arc},
};

use anyhow::Context;
use api::{AppState, AuthConfig, Jobs, ServerInfo, TripwireSimulation};
use chrono::{Duration, Utc};
use clap::{Parser, Subcommand};
use config::{AisSource, Config, KineisSource, RadarSource};
use domain::{OrgKind, Role};
use ingest::{mock::MockWorld, radar::RadarProvider};
use parking_lot::RwLock;
use store::Store;
use tokio::sync::{broadcast, mpsc};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "carpathum-server", version, about = "Carpathum Grid API server")]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the API and all ingestion (default).
    Serve,
    /// Apply database migrations and exit.
    Migrate,
    /// Create the operator organisation + a superadmin; with --demo also demo orgs, users and a tripwire.
    Bootstrap {
        #[arg(long)]
        email: String,
        #[arg(long, env = "BOOTSTRAP_PASSWORD")]
        password: String,
        #[arg(long, default_value = "Carpathum Grid")]
        org: String,
        #[arg(long)]
        demo: bool,
    },
    /// Import a recorded aisstream NDJSON file as history (timestamps shifted to end now), then classify.
    Import {
        file: PathBuf,
        /// Shift so the last message lands this many hours ago.
        #[arg(long, default_value_t = 0)]
        end_hours_ago: i64,
    },
    /// Record raw aisstream messages to an NDJSON file (no database needed).
    Record {
        #[arg(long)]
        out: PathBuf,
    },
    /// Decode a 23-byte Kinéis payload given as hex.
    Decode { hex: String },
    /// Print the OpenAPI spec as JSON (no database needed); used to generate app clients.
    Openapi,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    let json_logs = std::env::var("LOG_FORMAT").is_ok_and(|v| v == "json");
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,rumqttc=warn,tower_http=info"));
    if json_logs {
        tracing_subscriber::fmt().with_env_filter(filter).json().init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }

    let cli = Cli::parse();
    match cli.cmd.unwrap_or(Cmd::Serve) {
        Cmd::Decode { hex } => {
            let p = kineis_codec::TripwirePayload::decode_hex(&hex)?;
            println!("{p:#?}");
            Ok(())
        }
        Cmd::Record { out } => record(out).await,
        Cmd::Openapi => {
            println!("{}", serde_json::to_string_pretty(api::openapi::spec())?);
            Ok(())
        }
        cmd => {
            let cfg = Config::from_env()?;
            let store = Store::connect(&cfg.database_url, cfg.db_max_connections).await.context("connecting to PostgreSQL")?;
            store.migrate().await.context("running migrations")?;
            match cmd {
                Cmd::Migrate => {
                    tracing::info!("migrations applied");
                    Ok(())
                }
                Cmd::Bootstrap { email, password, org, demo } => bootstrap(&store, &email, &password, &org, demo).await,
                Cmd::Import { file, end_hours_ago } => import(cfg, store, file, end_hours_ago).await,
                _ => serve(cfg, store).await,
            }
        }
    }
}

fn http_client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent(concat!("carpathum-grid-server/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(60))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()?)
}

struct Wiring {
    state: AppState,
    ingest_rx: mpsc::Receiver<ingest::IngestMsg>,
    report_rx: mpsc::Receiver<uuid::Uuid>,
    radar_rx: mpsc::Receiver<api::RadarJob>,
    clock: pipeline::Clock,
}

async fn wire(cfg: &Config, store: Store) -> anyhow::Result<Wiring> {
    let (ingest_tx, ingest_rx) = mpsc::channel(50_000);
    let (report_tx, report_rx) = mpsc::channel(256);
    let (radar_tx, radar_rx) = mpsc::channel(1024);
    let (bus, _) = broadcast::channel(1024);
    let rules = store.load_rules().await?;
    let sim_on = store.setting::<bool>(TripwireSimulation::SETTING).await?.unwrap_or(false);
    let tripwire_sim = TripwireSimulation {
        available: cfg.kineis_source == KineisSource::Mock,
        interval_min: cfg.kineis_mock_interval_min.max(1),
        enabled: tokio::sync::watch::Sender::new(sim_on),
    };
    let state = AppState {
        store,
        live: Arc::default(),
        bus,
        jobs: Jobs { reports: report_tx, radar: radar_tx, ingest: ingest_tx },
        rules: Arc::new(RwLock::new(rules)),
        auth: Arc::new(AuthConfig::new(cfg.jwt_secret.as_bytes(), Duration::minutes(cfg.access_ttl_min), Duration::days(cfg.refresh_ttl_days))),
        info: Arc::new(ServerInfo {
            version: env!("CARGO_PKG_VERSION"),
            started_at: Utc::now(),
            area: cfg.area,
            ais_source: cfg.describe_ais(),
            radar_source: format!("{:?}", cfg.radar_source).to_lowercase(),
            kineis_source: format!("{:?}", cfg.kineis_source).to_lowercase(),
            gpsjam_source: format!("{:?}", cfg.gpsjam_source).to_lowercase(),
        }),
        tripwire_sim: Arc::new(tripwire_sim),
    };
    Ok(Wiring { state, ingest_rx, report_rx, radar_rx, clock: Arc::new(AtomicI64::new(Utc::now().timestamp_millis())) })
}

async fn serve(cfg: Config, store: Store) -> anyhow::Result<()> {
    let Wiring { state, ingest_rx, report_rx, radar_rx, clock } = wire(&cfg, store).await?;
    let http = http_client()?;

    // Warm the live cache so the map isn't empty after a restart.
    for (mmsi, name) in state.store.vessel_names().await? {
        state.live.set_name(mmsi, name);
    }
    for p in state.store.latest_positions(Utc::now() - Duration::hours(2)).await? {
        state.live.update(&p);
    }
    let today = Utc::now().date_naive();
    state.store.ensure_partitions((-1..=2).map(|d| today + Duration::days(d))).await?;

    // Sources
    let world = Arc::new(RwLock::new(MockWorld::new(42)));
    let tx = state.jobs.ingest.clone();
    match cfg.ais_source {
        AisSource::Aisstream => {
            let c = ingest::aisstream::Config {
                api_key: cfg.aisstream_api_key.clone().unwrap_or_default(),
                boxes: vec![cfg.area],
                record_to: cfg.ais_record_file.clone(),
            };
            tokio::spawn(ingest::aisstream::run(c, tx.clone()));
        }
        AisSource::Mock => {
            tokio::spawn(ingest::mock::run_ais(world.clone(), Duration::hours(cfg.mock_backfill_hours), tx.clone()));
        }
        AisSource::Replay => {
            let (file, speed, tx) = (cfg.replay_file.clone().unwrap_or_default(), cfg.replay_speed, tx.clone());
            tokio::spawn(async move {
                if let Err(e) = ingest::replay::run(&file, ingest::replay::Mode::Live { speed }, tx).await {
                    tracing::error!(error = %e, "replay failed");
                }
            });
        }
        AisSource::None => {}
    }
    match cfg.kineis_source {
        KineisSource::Mqtt => {
            let c = ingest::kineis::Config {
                host: cfg.mqtt_host.clone().unwrap_or_default(),
                port: cfg.mqtt_port,
                username: cfg.mqtt_username.clone(),
                password: cfg.mqtt_password.clone(),
                client_id: cfg.mqtt_client_id.clone(),
                topics: cfg.mqtt_topics.clone(),
                tls: cfg.mqtt_tls,
            };
            tokio::spawn(ingest::kineis::run(c, tx.clone()));
        }
        KineisSource::Mock => {
            let sim = &state.tripwire_sim;
            api::routes::tripwires::sync_sim_tripwire(&state.store, sim.is_enabled()).await?;
            let every = std::time::Duration::from_secs(sim.interval_min * 60);
            tokio::spawn(ingest::kineis::run_mock(TripwireSimulation::NODE_ID as u16, every, sim.enabled.subscribe(), tx.clone()));
        }
        KineisSource::None => {}
    }
    let provider = match cfg.radar_source {
        RadarSource::Sentinel => RadarProvider::SentinelHub(Arc::new(ingest::sentinel::SentinelHub::new(
            http.clone(),
            cfg.cdse_client_id.clone().unwrap_or_default(),
            cfg.cdse_client_secret.clone().unwrap_or_default(),
        ))),
        RadarSource::Mock => RadarProvider::Mock(Arc::new(ingest::mock::MockRadar::new(world.clone(), cfg.mock_radar_interval_h))),
        RadarSource::None => RadarProvider::Disabled,
    };
    let radar = radar::Radar { provider, budget: Arc::new(radar::Budget::new(cfg.radar_daily_limit)) };

    // Workers
    tokio::spawn(pipeline::Pipeline::new(state.clone(), cfg.area, clock.clone(), true, cfg.store_min_interval_s).run(ingest_rx));
    tokio::spawn(classifier::run(state.clone(), clock.clone()));
    tokio::spawn(radar::run(state.clone(), radar.clone(), radar_rx));
    tokio::spawn(reports::run(state.clone(), radar, report_rx));
    tokio::spawn(tasks::broadcast_positions(state.clone()));
    tokio::spawn(tasks::maintenance(state.clone(), cfg.clone()));
    tokio::spawn(tasks::gpsjam(state.clone(), cfg.clone(), http));

    let app = api::router(state.clone(), &cfg.cors_origins);
    let listener = tokio::net::TcpListener::bind(cfg.bind).await.with_context(|| format!("binding {}", cfg.bind))?;
    tracing::info!(
        bind = %cfg.bind,
        ais = %state.info.ais_source,
        radar = %state.info.radar_source,
        kineis = %state.info.kineis_source,
        gpsjam = %state.info.gpsjam_source,
        "carpathum-server listening (docs at /docs)"
    );
    axum::serve(listener, app).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("shutting down");
}

async fn bootstrap(store: &Store, email: &str, password: &str, org: &str, demo: bool) -> anyhow::Result<()> {
    api::auth::validate_password(password).map_err(|e| anyhow::anyhow!("{e}"))?;
    let op = match store.org_by_name(org).await? {
        Some(o) => o,
        None => store.create_org(org, OrgKind::Public).await?,
    };
    let hash = api::auth::hash_password(password.to_string()).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    match store.user_by_email(email).await? {
        Some(u) => {
            store.update_user(u.id, None, Some(Role::Superadmin), Some(true), Some(&hash)).await?;
            println!("updated superadmin {email}");
        }
        None => {
            store.create_user(op.id, email, Some("Operator"), &hash, Role::Superadmin).await?;
            println!("created superadmin {email} in org '{org}'");
        }
    }
    if demo {
        let demo_orgs = [("Demo Insurer", OrgKind::Commercial, "analyst@demo.local"), ("Romanian Border Police (demo)", OrgKind::Public, "officer@demo.local")];
        for (name, kind, user) in demo_orgs {
            let o = match store.org_by_name(name).await? {
                Some(o) => o,
                None => store.create_org(name, kind).await?,
            };
            if store.user_by_email(user).await?.is_none() {
                store.create_user(o.id, user, None, &hash, Role::Admin).await?;
            }
            println!("demo org '{name}' with admin {user} (same password)");
        }
        api::routes::tripwires::ensure_sim_tripwire(store).await?;
        println!("demo tripwire node 1 registered at the Sulina branch (simulation off until switched on in the app)");
    }
    Ok(())
}

async fn import(cfg: Config, store: Store, file: PathBuf, end_hours_ago: i64) -> anyhow::Result<()> {
    let Wiring { state, clock, .. } = wire(&cfg, store).await?;
    // A private channel: it closes when the replay finishes, which stops the pipeline.
    let (tx, rx) = mpsc::channel(50_000);
    let end = Utc::now() - Duration::hours(end_hours_ago);
    let pipe = tokio::spawn(pipeline::Pipeline::new(state.clone(), cfg.area, clock, false, cfg.store_min_interval_s).run(rx));
    let sent = ingest::replay::run(&file, ingest::replay::Mode::Import { end }, tx).await?;
    pipe.await?;
    let mut total = 0;
    loop {
        let n = classifier::classify_pending(&state, Utc::now() + Duration::days(1), 1000).await?;
        total += n;
        if n == 0 {
            break;
        }
    }
    println!("imported {sent} messages, classified {total} events");
    Ok(())
}

async fn record(out: PathBuf) -> anyhow::Result<()> {
    let key = std::env::var("AISSTREAM_API_KEY").context("AISSTREAM_API_KEY is required")?;
    let area = config::parse_bbox(&std::env::var("AREA").unwrap_or_else(|_| config::DEFAULT_AREA.into()))?;
    let (tx, mut rx) = mpsc::channel(10_000);
    tokio::spawn(ingest::aisstream::run(ingest::aisstream::Config { api_key: key, boxes: vec![area], record_to: Some(out.clone()) }, tx));
    let mut n = 0u64;
    println!("recording to {} (Ctrl+C to stop)", out.display());
    loop {
        tokio::select! {
            m = rx.recv() => { if m.is_none() { break } n += 1; if n.is_multiple_of(1000) { println!("{n} messages"); } }
            _ = tokio::signal::ctrl_c() => break,
        }
    }
    println!("recorded {n} messages");
    Ok(())
}
