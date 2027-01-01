//! Tells the owner of the Hubs when one of them stops answering, and when it is
//! back.
//!
//! The panel runs on another machine than the Hubs, so it notices what they
//! cannot report themselves. Nobody notices this way that the panel is down.

use std::time::Duration;

use anyhow::{Context, Result, ensure};
use crustline_core::record::Network;
use crustline_net::hub::{HubAddress, HubConnector};
use serde_json::json;

/// How often the Hubs are asked.
pub const EVERY: Duration = Duration::from_secs(60);
const PATIENCE: Duration = Duration::from_secs(20);
/// So many silent rounds are more than a restart or a lost packet.
const ROUNDS: u32 = 3;

struct Watched {
    /// Without the HubID.
    name: String,
    hub: HubConnector,
    silent_rounds: u32,
    /// Whether the channel was told that it does not answer.
    is_reported: bool,
}

impl Watched {
    async fn ask(&mut self) {
        let answer = tokio::time::timeout(PATIENCE, self.hub.get("info", &[])).await;
        let answer = answer.context("no answer in time").flatten();
        match answer.and_then(|info| info.context("it is not a Hub")) {
            Ok(_) => self.silent_rounds = 0,
            Err(error) => {
                self.silent_rounds = self.silent_rounds.saturating_add(1);
                eprintln!("{} does not answer: {error:#}", self.name);
            }
        }
    }

    fn is_down(&self) -> bool {
        self.silent_rounds >= ROUNDS
    }

    /// Whether the channel does not know yet how it is.
    fn has_news(&self) -> bool {
        // One silent round after a failure does not make it well again.
        self.is_down() != self.is_reported && (self.is_down() || self.silent_rounds == 0)
    }
}

pub struct Watch {
    hubs: Vec<Watched>,
    client: reqwest::Client,
    /// A webhook of a channel in Fluxer. Whoever has it can write there.
    channel: String,
}

impl Watch {
    pub fn new(hubs: Vec<HubAddress>, network: Network, channel: String) -> Result<Self> {
        let is_local = channel.starts_with("http://127.0.0.1:");
        ensure!(
            channel.starts_with("https://") || is_local,
            "the address of the channel for alerts has to start with https://"
        );
        let hubs = hubs.into_iter().map(|hub| Watched {
            name: hub.to_string(),
            hub: HubConnector::new(hub, network),
            silent_rounds: 0,
            is_reported: false,
        });
        Ok(Self {
            hubs: hubs.collect(),
            client: reqwest::Client::builder().timeout(PATIENCE).build()?,
            channel,
        })
    }

    /// Asks every Hub once and reports what has changed. What could not be
    /// reported is tried again in the next round.
    pub async fn round(&mut self) {
        for hub in &mut self.hubs {
            hub.ask().await;
        }
        if !self.hubs.iter().any(Watched::has_news) {
            return;
        }
        match self.send(&self.news()).await {
            Ok(()) => {
                for hub in self.hubs.iter_mut().filter(|hub| hub.has_news()) {
                    hub.is_reported = hub.is_down();
                }
            }
            Err(error) => eprintln!("nobody was told about the Hubs: {error:#}"),
        }
    }

    /// In Russian, the language of the one who reads it.
    fn news(&self) -> String {
        let news = self.hubs.iter().filter(|hub| hub.has_news());
        let mut lines: Vec<_> = news
            .map(|hub| match hub.is_down() {
                true => format!("🔴 Хаб {} не отвечает.", hub.name),
                false => format!("🟢 Хаб {} снова отвечает.", hub.name),
            })
            .collect();
        let down = self.hubs.iter().filter(|hub| hub.is_down()).count();
        if down == self.hubs.len() {
            lines.push("Сейчас не отвечает ни один хаб.".to_owned());
        } else if down > 0 {
            lines.push(format!(
                "Работает хабов: {} из {}.",
                self.hubs.len() - down,
                self.hubs.len()
            ));
        }
        lines.join("\n")
    }

    async fn send(&self, text: &str) -> Result<()> {
        let body = json!({ "content": text }).to_string();
        let request = self
            .client
            .post(&self.channel)
            .header("content-type", "application/json")
            .body(body);
        // The address is a secret, and an error would name it in the log.
        let answer = request.send().await.map_err(reqwest::Error::without_url)?;
        answer
            .error_for_status()
            .map_err(reqwest::Error::without_url)?;
        Ok(())
    }
}
