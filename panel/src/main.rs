use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use crustline_core::record::Network;
use opentrack_panel::store::Store;
use opentrack_panel::{Panel, router};

/// How often the list of approved servers is read.
const APPROVED_EVERY: Duration = Duration::from_secs(5 * 60);

#[derive(Parser)]
#[command(about = "The panel of OpenTrack, where owners manage their servers")]
struct Options {
    /// How browsers and servers reach the panel.
    #[arg(long, default_value = "https://panel.opentrack.online")]
    address: String,
    /// Where the program listens. A web server with the certificate stands before it.
    #[arg(long, default_value = "127.0.0.1:8090")]
    listen: SocketAddr,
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
    let store = Store::open(&options.database).context("opening the database")?;
    let panel = Arc::new(Panel::new(&options.address, Network(network), store)?);
    tokio::spawn(panel.clone().keep_order());
    tokio::spawn(watch_approved(panel.clone(), options.approved));
    let listener = tokio::net::TcpListener::bind(options.listen).await?;
    println!(
        "the panel {} listens on {}",
        options.address, options.listen
    );
    let app = router(panel).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app)
        .with_graceful_shutdown(async { drop(tokio::signal::ctrl_c().await) })
        .await?;
    Ok(())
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
