//! The Tor connector: Arti, started when first needed, with its directory cache in the app's
//! private storage. Every connection goes through Tor; nothing here has a direct route.

use crate::client::{Connector, Io};
use crate::relays::Address;
use arti_client::{StreamPrefs, TorClient, config::TorClientConfigBuilder};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::OnceCell;

type Tor = Arc<TorClient<tor_rtcompat::PreferredRuntime>>;

/// Building the first circuits can take a while on a cold start.
const BOOTSTRAP_TIMEOUT: Duration = Duration::from_secs(150);
/// After a failed start, further requests fail at once for this long instead of waiting again.
const RETRY_AFTER: Duration = Duration::from_secs(60);

pub struct TorConnector {
    dir: PathBuf,
    client: OnceCell<Tor>,
    failed_at: Mutex<Option<Instant>>,
    tls: Arc<rustls::ClientConfig>,
}

impl TorConnector {
    /// `dir` holds Arti's state and cache (created if missing).
    #[allow(deprecated)] // the ring provider is what the app ships
    pub fn new(dir: PathBuf) -> Result<Self, String> {
        let roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Self {
            dir,
            client: OnceCell::new(),
            failed_at: Mutex::new(None),
            tls: Arc::new(tls),
        })
    }

    async fn start(&self) -> Result<Tor, String> {
        #[allow(unused_mut)]
        let mut builder = TorClientConfigBuilder::from_directories(
            self.dir.join("state"),
            self.dir.join("cache"),
        );
        // The app's files directory is private to the app, but its parents on Android are owned by
        // the system, which Arti's default ownership checks refuse.
        #[cfg(target_os = "android")]
        builder.storage().permissions().dangerously_trust_everyone();
        let config = builder.build().map_err(|e| e.to_string())?;
        match tokio::time::timeout(BOOTSTRAP_TIMEOUT, TorClient::create_bootstrapped(config)).await
        {
            Ok(Ok(client)) => Ok(client),
            Ok(Err(e)) => Err(format!("tor did not start: {e}")),
            Err(_) => Err("tor did not start in time".into()),
        }
    }
}

impl Connector for TorConnector {
    type Isolation = StreamPrefs;

    fn isolation(&self) -> StreamPrefs {
        let mut prefs = StreamPrefs::new();
        prefs.new_isolation_group();
        prefs
    }

    async fn ready(&self) -> Result<(), String> {
        if self.client.initialized() {
            return Ok(());
        }
        if let Some(at) = *self.failed_at.lock().unwrap_or_else(|p| p.into_inner())
            && at.elapsed() < RETRY_AFTER
        {
            return Err("tor is not available yet".into());
        }
        match self.client.get_or_try_init(|| self.start()).await {
            Ok(_) => Ok(()),
            Err(e) => {
                *self.failed_at.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
                Err(e)
            }
        }
    }

    async fn connect(
        &self,
        address: &Address,
        isolation: &StreamPrefs,
    ) -> Result<Box<dyn Io>, String> {
        let tor = self.client.get().ok_or("tor is not running")?;
        let tcp = tor
            .connect_with_prefs((address.host.as_str(), address.port), isolation)
            .await
            .map_err(|e| format!("tor connect: {e}"))?;
        if !address.tls {
            return Ok(Box::new(tcp));
        }
        let name = rustls::pki_types::ServerName::try_from(address.host.clone())
            .map_err(|e| e.to_string())?;
        let tls = tokio_rustls::TlsConnector::from(self.tls.clone())
            .connect(name, tcp)
            .await
            .map_err(|e| format!("tls: {e}"))?;
        Ok(Box::new(tls))
    }
}
