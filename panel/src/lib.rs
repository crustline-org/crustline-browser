//! The panel of OpenTrack.
//!
//! Owners manage their servers here without running a panel themselves. The
//! servers connect to it ([`nodes`]), people sign in with a passkey
//! ([`owners`]), and a link from the machine of a server makes its owner.

pub mod adding;
pub mod approved;
pub mod backup;
pub mod listing;
pub mod nodes;
pub mod owners;
mod page;
pub mod secret;
pub mod servers;
pub mod store;
pub mod watch;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use axum::Router;
use axum::body::Bytes;
use crustline_approved::Approved;
use crustline_core::record::Network;
use webauthn_rs::prelude::{Url, Webauthn, WebauthnBuilder};

pub use crustline_net::system_clock as now;

use crate::adding::Installers;
use crate::listing::Listing;
use crate::nodes::Nodes;
use crate::owners::Ceremonies;
use crate::servers::Pictures;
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
    listing: Mutex<Listing>,
    /// The list behind `listing`, as it was signed.
    approved: Mutex<Option<Approved>>,
    /// What the site shows. Nothing while the Hubs are silent.
    servers: Mutex<Option<Bytes>>,
    /// Those of the servers that the site shows.
    pictures: Mutex<Pictures>,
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
            listing: Mutex::default(),
            approved: Mutex::default(),
            servers: Mutex::default(),
            pictures: Mutex::default(),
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

    fn listing(&self) -> MutexGuard<'_, Listing> {
        self.listing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn approved(&self) -> MutexGuard<'_, Option<Approved>> {
        self.approved.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn page_of_servers(&self) -> MutexGuard<'_, Option<Bytes>> {
        self.servers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn pictures(&self) -> MutexGuard<'_, Pictures> {
        self.pictures.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes the list that the launcher shows, unless a newer one is known.
    pub fn set_approved(&self, list: &Approved) -> Result<()> {
        let listing: Listing = list.content()?;
        let mut known = self.listing();
        if listing.version >= known.version {
            *known = listing;
            *self.approved() = Some(list.clone());
        }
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
        .merge(servers::router())
        .merge(page::router())
        .with_state(panel)
}
