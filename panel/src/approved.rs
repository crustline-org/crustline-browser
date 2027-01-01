//! Where the signed list of servers comes from.
//!
//! It lies in several places, and any of them may be down or behind. The
//! signature and the version are what counts, so the newest list wins.

use std::time::Duration;

use anyhow::{Context, Result};
use crustline_approved::{Approved, Key};
use crustline_core::record::Network;
use crustline_net::hub::{HubAddress, HubConnector};
use tokio::task::JoinSet;

const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Clone)]
enum Place {
    File(String),
    Hub(std::sync::Arc<HubConnector>),
}

impl Place {
    async fn read(&self) -> Result<Option<Vec<u8>>> {
        match self {
            Self::File(address) => {
                let client = reqwest::Client::builder().timeout(PATIENCE).build()?;
                let answer = client.get(address).send().await?.error_for_status()?;
                Ok(Some(answer.bytes().await?.into()))
            }
            Self::Hub(hub) => hub.get("approved", &[]).await,
        }
    }
}

pub struct Places {
    places: Vec<(String, Place)>,
    keys: Vec<Key>,
    network: Network,
}

impl Places {
    pub fn new(
        files: Vec<String>,
        hubs: Vec<HubAddress>,
        keys: Vec<Key>,
        network: Network,
    ) -> Self {
        let files = files
            .into_iter()
            .map(|file| (file.clone(), Place::File(file)));
        let hubs = hubs.into_iter().map(|hub| {
            let name = hub.to_string();
            (name, Place::Hub(HubConnector::new(hub, network).into()))
        });
        Self {
            places: files.chain(hubs).collect(),
            keys,
            network,
        }
    }

    /// The newest list of all places. An error if none has a valid one.
    pub async fn newest(&self) -> Result<Approved> {
        let mut answers = JoinSet::new();
        for (name, place) in self.places.clone() {
            answers.spawn(async move {
                let answer = tokio::time::timeout(PATIENCE, place.read()).await;
                (name, answer.context("no answer in time").flatten())
            });
        }
        let mut newest: Option<Approved> = None;
        while let Some(answer) = answers.join_next().await {
            let (name, file) = answer?;
            let list = file.and_then(|file| {
                let read = |file: Vec<u8>| Approved::read(&file, &self.keys, self.network);
                file.map(read).transpose()
            });
            match list {
                Ok(Some(list)) if newest.as_ref().is_none_or(|one| one.version < list.version) => {
                    newest = Some(list);
                }
                Ok(_) => {}
                Err(error) => eprintln!("{name} gives no list of servers: {error:#}"),
            }
        }
        newest.context("no place has the signed list of servers")
    }
}
