use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use crustline_approved::Key;
use crustline_core::record::Network;
use crustline_net::hub::HubAddress;
use opentrack_panel::approved::Places;
use opentrack_panel::backup::Backups;
use opentrack_panel::servers::{self, Hubs};
use opentrack_panel::store::Store;
use opentrack_panel::watch::{self, Watch};
use opentrack_panel::{Panel, router};

/// How often the list of approved servers is read.
const APPROVED_EVERY: Duration = Duration::from_secs(60);

/// How soon the servers are asked for again while there are none for the site.
const SOON: Duration = Duration::from_secs(10);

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
    /// Where the signed list of servers lies that the launcher shows. Can be repeated.
    #[arg(
        long,
        default_value = "https://opentrack-server-pictures.b-cdn.net/approved.json"
    )]
    approved: Vec<String>,
    /// A Hub that also carries the list. Can be repeated.
    #[arg(long = "hub", default_values = [
        "https://208.66.108.75:8443#998ed919049bf4709824f2c0730279b2f9a0b34a528a5d1682688423bb7ad58d",
        "https://131.196.198.241:8443#3d34f4051b0f46b7519b11cd6ae4f6b2a43c8b741a098edb1e9d0b29b078c223",
    ])]
    hubs: Vec<HubAddress>,
    /// A webhook of a channel that is told when a Hub stops answering.
    #[arg(long, env = "PANEL_ALERTS", hide_env_values = true)]
    alerts: Option<String>,
    /// Who may sign the list, the same keys as in the launcher. Can be repeated.
    #[arg(long = "approved-key", default_values = [
        "025656f5b74dbc99b4d4a5a8708f48e94c98942726ed748e165f1fc47fd9d9eaca",
        "03981317ce3684e4d0980c858fc5420d964ac44fff41abd976a905773f4fa07b47",
        "02038c73a2cf94ec441818b43e950baccea83a060c62e1df29eef205e6bc304848",
    ])]
    approved_keys: Vec<String>,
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
    // An empty value is how some hostings show a setting that is not set.
    if let Some(channel) = options.alerts.filter(|channel| !channel.is_empty()) {
        let hubs = Watch::new(options.hubs.clone(), Network(network), channel)?;
        tokio::spawn(watch_hubs(hubs));
    }
    let keys = options.approved_keys.iter().map(|key| key.parse());
    let keys = keys.collect::<Result<Vec<Key>>>().context("the keys")?;
    let places = Places::new(
        options.approved,
        options.hubs.clone(),
        keys,
        Network(network),
    );
    tokio::spawn(watch_approved(panel.clone(), places));
    let keys = options.approved_keys.iter().map(|key| key.parse());
    let hubs = Hubs::new(options.hubs, Network(network), keys.collect::<Result<_>>()?);
    tokio::spawn(watch_servers(panel.clone(), hubs));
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
async fn watch_approved(panel: Arc<Panel>, places: Places) {
    loop {
        let list = places.newest().await;
        let pause = match list.and_then(|list| panel.set_approved(&list)) {
            Ok(()) => APPROVED_EVERY,
            Err(error) => {
                eprintln!("the approved servers are not known: {error:#}");
                Duration::from_secs(20)
            }
        };
        tokio::time::sleep(pause).await;
    }
}

async fn watch_hubs(mut hubs: Watch) {
    loop {
        hubs.round().await;
        tokio::time::sleep(watch::EVERY).await;
    }
}

/// For the site.
async fn watch_servers(panel: Arc<Panel>, mut hubs: Hubs) {
    loop {
        let is_known = hubs.round(&panel).await;
        // At the start, the signed list may come a little later.
        let pause = if is_known { servers::EVERY } else { SOON };
        tokio::time::sleep(pause).await;
    }
}
