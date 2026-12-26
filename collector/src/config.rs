//! The configuration file of the collector.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use crustline_core::record::Network;
use crustline_net::hub::HubAddress;
use serde::Deserialize;

pub struct Config {
    pub network: Network,
    pub hubs: Vec<HubAddress>,
    pub output: PathBuf,
    pub state: PathBuf,
    /// The folder with the numbers of players for the charts of the module.
    pub history: PathBuf,
    interval_seconds: u64,
    grace_minutes: u64,
    /// By the game identifier of an announcement. Other games are not shown.
    pub games: BTreeMap<String, Game>,
    /// By ServerID in hexadecimal.
    pub servers: BTreeMap<String, Extra>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    network: String,
    hubs: Vec<String>,
    output: PathBuf,
    state: PathBuf,
    #[serde(default = "default_interval")]
    interval_seconds: u64,
    #[serde(default = "default_grace")]
    grace_minutes: u64,
    games: BTreeMap<String, Game>,
    #[serde(default)]
    servers: BTreeMap<String, Extra>,
}

/// Where the page puts the servers of one game identifier.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    /// `gta-sa`, `gta-v` or `gta-vi`.
    pub game: String,
    pub platform: String,
    /// Mode of the servers that have none of their own.
    #[serde(default = "default_mode")]
    pub mode: String,
}

/// What this site knows about a server and the network does not carry.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extra {
    pub mode: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub image: Option<String>,
    pub connect_url: Option<String>,
    /// Keeps the server off the page.
    #[serde(default)]
    pub hidden: bool,
}

fn default_interval() -> u64 {
    60
}

fn default_grace() -> u64 {
    20
}

fn default_mode() -> String {
    "Other".to_owned()
}

impl Config {
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?;
        let file: File = toml::from_str(&text).with_context(|| format!("in {}", path.display()))?;
        let mut network = [0; 8];
        hex::decode_to_slice(&file.network, &mut network)
            .context("`network` is not 16 hexadecimal digits")?;
        ensure!(!file.hubs.is_empty(), "`hubs` names no Hub");
        let hubs = file.hubs.iter().map(|address| {
            address
                .parse()
                .with_context(|| format!("`{address}` is not the address of a Hub"))
        });
        ensure!(file.interval_seconds > 0, "`interval_seconds` is zero");
        // Paths are relative to the configuration file, not to the folder
        // from which the collector happens to be started.
        let base = path.parent().unwrap_or(Path::new(""));
        Ok(Self {
            network: Network(network),
            hubs: hubs.collect::<Result<_>>()?,
            history: base.join(file.output.with_file_name("history")),
            output: base.join(file.output),
            state: base.join(file.state),
            interval_seconds: file.interval_seconds,
            grace_minutes: file.grace_minutes,
            games: file.games,
            servers: file
                .servers
                .into_iter()
                .map(|(id, extra)| (id.to_lowercase(), extra))
                .collect(),
        })
    }

    pub fn interval(&self) -> Duration {
        Duration::from_secs(self.interval_seconds)
    }

    /// How long a server may be missing before its uptime starts again, in
    /// milliseconds.
    pub fn grace(&self) -> u64 {
        self.grace_minutes * 60_000
    }
}
