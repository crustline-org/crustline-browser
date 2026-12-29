//! The panel of OpenTrack.
//!
//! Owners manage their servers here without running a panel themselves. The
//! servers connect to it ([`nodes`]), people sign in with a passkey
//! ([`owners`]), and a link from the machine of a server makes its owner.

pub mod adding;
pub mod backup;
pub mod nodes;
pub mod owners;
mod page;
pub mod secret;
pub mod store;

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use axum::Router;
use crustline_core::record::Network;
use serde::Deserialize;
use webauthn_rs::prelude::{Url, Webauthn, WebauthnBuilder};

pub use crustline_net::system_clock as now;

use crate::adding::Installers;
use crate::nodes::Nodes;
use crate::owners::Ceremonies;
use crate::store::{Role, ServerId, Store};

pub struct Panel {
    /// How browsers and servers reach the panel, such as `https://panel.example`.
    origin: String,
    /// Whether every request comes through a proxy that names the caller.
    is_behind_proxy: bool,
    network: Network,
    store: Mutex<Store>,
    nodes: Nodes,
    webauthn: Webauthn,
    ceremonies: Ceremonies,
    installers: Installers,
    /// The servers in the signed list of the launcher, in hexadecimal.
    approved: Mutex<HashSet<String>>,
}

impl Panel {
    pub fn new(address: &str, network: Network, store: Store) -> Result<Self> {
        let url: Url = address.parse().context("the address of the panel")?;
        let host = url.host_str().context("the address needs a domain")?;
        ensure!(
            url.scheme() == "https" || host == "localhost",
            "the address of the panel has to start with https://"
        );
        ensure!(url.path() == "/", "the address must have only a domain");
        let webauthn = WebauthnBuilder::new(host, &url)?
            .rp_name("OpenTrack")
            .build()?;
        Ok(Self {
            origin: url.origin().ascii_serialization(),
            is_behind_proxy: false,
            network,
            store: Mutex::new(store),
            nodes: Nodes::default(),
            webauthn,
            ceremonies: Ceremonies::default(),
            installers: Installers::default(),
            approved: Mutex::default(),
        })
    }

    /// For a hosting where only its proxy can reach the panel.
    pub fn behind_proxy(mut self, is_behind: bool) -> Self {
        self.is_behind_proxy = is_behind;
        self
    }

    /// Grows with every change of the database.
    pub fn changes(&self) -> u64 {
        self.store().changes()
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn make_link(&self, server: &ServerId, role: Role, lifetime: u64) -> Result<String> {
        let code = secret::code();
        self.store()
            .add_link(&code, server, role, now() + lifetime)?;
        Ok(format!("{}/{code}", self.origin))
    }

    fn is_approved(&self, server: &ServerId) -> bool {
        let approved = self.approved.lock().unwrap_or_else(PoisonError::into_inner);
        approved.contains(&hex::encode(server))
    }

    /// Takes the list that the launcher shows. The panel only tells owners about
    /// it, so the signature is left to the launcher.
    pub fn set_approved(&self, list: &str) -> Result<()> {
        #[derive(Deserialize)]
        struct Outer {
            signed: String,
        }
        #[derive(Deserialize)]
        struct Inner {
            servers: Vec<Entry>,
        }
        #[derive(Deserialize)]
        struct Entry {
            id: String,
        }
        let Outer { signed } = serde_json::from_str(list)?;
        let Inner { servers } = serde_json::from_str(&signed)?;
        let ids = servers.into_iter().map(|server| server.id).collect();
        *self.approved.lock().unwrap_or_else(PoisonError::into_inner) = ids;
        Ok(())
    }

    /// Does every minute what no visitor waits for.
    pub async fn keep_order(self: Arc<Self>) {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            self.nodes.tidy();
            self.installers.tidy();
            if let Err(error) = self.store().tidy(now()) {
                eprintln!("old sessions and links stay: {error:#}");
            }
            for server in self.nodes.connected() {
                self.pass_on_bans(&server).await;
            }
        }
    }
}

pub fn router(panel: Arc<Panel>) -> Router {
    nodes::router()
        .merge(adding::installers())
        .merge(owners::router())
        .merge(page::router())
        .with_state(panel)
}
