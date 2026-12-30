use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use crustline_core::record::Network;
use opentrack_panel::backup::Backups;
use opentrack_panel::store::Store;
use opentrack_panel::{Panel, router};

/// How often the list of approved servers is read.
const APPROVED_EVERY: Duration = Duration::from_secs(5 * 60);

/// How often changes are copied.
const COPIED_EVERY: Duration = Duration::from_secs(10 * 60);
/// Servers ask again by themselves, so their open requests may be cut off.
const LAST_ANSWERS: Duration = Duration::from_secs(3);

#[derive(Parser)]
#[command(about = "The panel of OpenTrack, where owners manage their servers")]
struct Options {
    /// How browsers and servers reach the panel.
    #[arg(long, default_value = "https://panel.opentrack.online")]
    address: String,
    /// Where the program listens. A web server with the certificate stands before it.
    #[arg(long, default_value = "127.0.0.1:8090")]
    listen: SocketAddr,
    /// Believe the X-Forwarded-For of everybody. Only for a hosting where
    /// nobody but its proxy reaches the panel.
    #[arg(long)]
    behind_proxy: bool,
    /// The folder of a file storage for copies of the database.
    #[arg(long, env = "PANEL_BACKUP", requires = "backup_key")]
    backup: Option<String>,
    /// The password of that storage.
    #[arg(long, env = "PANEL_BACKUP_KEY", hide_env_values = true)]
    backup_key: Option<String>,
    #[arg(long, default_value = "panel.db")]
    database: PathBuf,
    /// The network, in hexadecimal.
    #[arg(long, default_value = "6372757374706f63")]
    network: String,
    /// The signed list of servers that the launcher shows.
    #[arg(
        long,
        default_value = "https://raw.githubusercontent.com/crustline-org/opentrack-launcher/main/brand/approved.json"
    )]
    approved: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    let options = Options::parse();
    let mut network = [0; 8];
    hex::decode_to_slice(&options.network, &mut network).context("the network")?;
    let backups = match (&options.backup, &options.backup_key) {
        (Some(folder), Some(key)) => Some(Arc::new(Backups::new(folder, key)?)),
        _ => None,
    };
    if let Some(backups) = &backups {
        let restored = backups.restore(&options.database).await;
        if restored.context("fetching the copy of the database")? {
            println!("the database was missing, so its last copy is used");
        }
    }
    let store = Store::open(&options.database).context("opening the database")?;
    let panel = Panel::new(&options.address, Network(network), store)?;
    let panel = Arc::new(panel.behind_proxy(options.behind_proxy));
    tokio::spawn(panel.clone().keep_order());
    tokio::spawn(watch_approved(panel.clone(), options.approved));
    if let Some(backups) = backups.clone() {
        tokio::spawn(copy(panel.clone(), backups, options.database.clone()));
    }
    let listener = tokio::net::TcpListener::bind(options.listen).await?;
    println!(
        "the panel {} listens on {}",
        options.address, options.listen
    );
    let app = router(panel.clone()).into_make_service_with_connect_info::<SocketAddr>();
    let stopping = Arc::new(tokio::sync::Notify::new());
    let told = stopping.clone();
    let served = axum::serve(listener, app).with_graceful_shutdown(async move {
        stopped().await;
        told.notify_one();
    });
    tokio::select! {
        ended = served => ended?,
        () = async { stopping.notified().await; tokio::time::sleep(LAST_ANSWERS).await } => {}
    }
    if let Some(backups) = backups {
        backups.save(&panel, &options.database).await?;
    }
    Ok(())
}

/// Containers and services are stopped with SIGTERM, people press Ctrl+C.
async fn stopped() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut asked) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = asked.recv() => return,
                _ = tokio::signal::ctrl_c() => return,
            }
        }
    }
    drop(tokio::signal::ctrl_c().await);
}

/// Copies the database when something in it has changed.
async fn copy(panel: Arc<Panel>, backups: Arc<Backups>, database: PathBuf) {
    let mut copied = None;
    loop {
        let changes = panel.changes();
        if copied != Some(changes) {
            match backups.save(&panel, &database).await {
                Ok(()) => copied = Some(changes),
                Err(error) => eprintln!("the database was not copied: {error:#}"),
            }
        }
        tokio::time::sleep(COPIED_EVERY).await;
    }
}

/// Without the list, owners read that their server is still being looked at.
async fn watch_approved(panel: Arc<Panel>, address: String) {
    let read = async || {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()?;
        let answer = client.get(&address).send().await?.error_for_status()?;
        panel.set_approved(&answer.text().await?)
    };
    loop {
        let pause = match read().await {
            Ok(()) => APPROVED_EVERY,
            Err(error) => {
                eprintln!("the approved servers are not known: {error:#}");
                Duration::from_secs(20)
            }
        };
        tokio::time::sleep(pause).await;
    }
}
