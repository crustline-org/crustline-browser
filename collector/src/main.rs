//! Reads the catalogs of several Hubs and writes the list that the page shows.
//!
//! The Hubs are not trusted: every announcement is verified before it is used.
//! What the network does not carry, such as the picture and the mode of a
//! server, comes from the configuration of this site.

mod config;
mod history;
mod output;
mod state;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use crustline_client::catalog::{Catalog, merge};
use crustline_client::gather::{Outcome, Question, gather};
use crustline_client::hub::HubClient;
use crustline_net::system_clock;

use crate::config::Config;
use crate::state::State;

/// How long a slow Hub is waited for once another one has answered.
const PATIENCE: Duration = Duration::from_secs(4);

#[derive(Parser)]
#[command(about = "Writes the server list of the monitoring page")]
struct Options {
    /// Configuration file.
    #[arg(long, default_value = "collector.toml")]
    config: PathBuf,
    /// Collect once and stop.
    #[arg(long)]
    once: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let options = Options::parse();
    let config = Config::read(&options.config)?;
    let mut state = State::read(&config.state)?;
    loop {
        match collect(&config).await {
            Ok((catalog, is_complete)) => {
                let now = system_clock();
                let servers = output::servers(&config, &catalog);
                state.observe(&servers, now, config.grace());
                let page = output::page(servers, &state, now);
                output::write(&config.output, &page)?;
                // An incomplete list would look like players who left.
                if is_complete {
                    state
                        .charts
                        .observe(&history::counts(&config, &catalog), now);
                    state.charts.write(&config, now)?;
                }
                state.write(&config.state)?;
                eprintln!("{} servers online", page.servers.len());
            }
            // The page keeps the last list. A list without servers would be
            // wrong, because the servers have not gone anywhere.
            Err(error) => eprintln!("nothing collected: {error:#}"),
        }
        if options.once {
            return Ok(());
        }
        tokio::select! {
            () = tokio::time::sleep(config.interval()) => {}
            result = tokio::signal::ctrl_c() => return result.context("waiting for the stop signal"),
        }
    }
}

/// Asks all Hubs at once. One that fails does not affect the others. Also
/// returns whether any of them gave its whole list.
async fn collect(config: &Config) -> Result<(Catalog, bool)> {
    let clients = config
        .hubs
        .iter()
        .map(|address| HubClient::new(address.clone(), config.network))
        .collect();
    let mut answers = Vec::new();
    let mut readable = false;
    let mut is_complete = false;
    let gathered = gather(clients, &Question::Servers(None), PATIENCE).await;
    for (address, answer) in config.hubs.iter().zip(gathered) {
        match answer.outcome {
            Outcome::Complete => is_complete = true,
            Outcome::Failed(error) => eprintln!("{address}: {error:#}"),
            Outcome::Unfinished => eprintln!("{address}: too slow, some servers may be missing"),
        }
        readable |= is_complete || !answer.entries.is_empty();
        answers.push(answer.entries);
    }
    anyhow::ensure!(readable, "no Hub could be read");
    let catalog = merge(config.network, &answers, system_clock());
    for (hub, code) in &catalog.refused {
        eprintln!("{}: refused an announcement: {code}", config.hubs[*hub]);
    }
    Ok((catalog, is_complete))
}
