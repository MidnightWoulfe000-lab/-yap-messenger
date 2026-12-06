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
        // Direct hand-over connects to friends' onion addresses; relays are never onion addresses.
        prefs.connect_to_onion_services(tor_config::BoolOrAuto::Explicit(true));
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

/// A running onion service. Dropping it takes the service down.
pub struct OnionHost {
    /// The service's address, `xxxx.onion`.
    pub address: String,
    task: tokio::task::JoinHandle<()>,
    service: Arc<tor_hsservice::RunningOnionService>,
}

impl OnionHost {
    /// Waits until Tor reports the service reachable, which is when its descriptor is published and
    /// friends can find it. Gives up after `limit`, or earlier when the service is broken. The
    /// error says why, in words that carry no address.
    pub async fn wait_published(&self, limit: Duration) -> Result<(), String> {
        use futures_util::StreamExt;
        use tor_hsservice::status::State;
        let mut events = self.service.status_events();
        let watch = async {
            while let Some(status) = events.next().await {
                match status.state() {
                    State::Running | State::DegradedReachable => return Ok(()),
                    State::Broken => {
                        return Err("tor reported the onion service as broken".to_owned());
                    }
                    // Components report Shutdown until they have started, so this is not an
                    // error here; a service that never starts runs into the time limit.
                    State::Shutdown => {}
                    _ => {}
                }
            }
            Err("the onion service status ended".to_owned())
        };
        match tokio::time::timeout(limit, watch).await {
            Ok(result) => result,
            Err(_) => Err("the onion service was not published in time".to_owned()),
        }
    }
}

impl Drop for OnionHost {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl TorConnector {
    /// Hosts an onion service named `nickname` (its keys live in Arti's state directory under that
    /// name, so the same nickname is the same address, and a new one is a new address). Streams
    /// to [`crate::direct::PORT`] are accepted and sent on `accept`; others are refused. When the
    /// channel is full the stream is dropped.
    pub async fn host_onion(
        &self,
        nickname: &str,
        accept: tokio::sync::mpsc::Sender<Box<dyn Io>>,
    ) -> Result<OnionHost, String> {
        use futures_util::StreamExt;
        use tor_hsservice::{HsNickname, config::OnionServiceConfigBuilder};
        self.ready().await?;
        let tor = self.client.get().ok_or("tor is not running")?.clone();
        let nick = HsNickname::new(nickname.to_owned()).map_err(|e| e.to_string())?;
        let config = OnionServiceConfigBuilder::default()
            .nickname(nick)
            .build()
            .map_err(|e| e.to_string())?;
        let (service, requests) = tor
            .launch_onion_service(config)
            .map_err(|e| format!("onion service: {e}"))?
            .ok_or("onion service is disabled")?;
        let address = {
            use safelog::DisplayRedacted;
            service
                .onion_address()
                .ok_or("onion address not available")?
                .display_unredacted()
                .to_string()
        };
        let task = tokio::spawn(async move {
            let mut streams = Box::pin(tor_hsservice::handle_rend_requests(requests));
            while let Some(request) = streams.next().await {
                let accept = accept.clone();
                tokio::spawn(async move {
                    let wanted = matches!(
                        request.request(),
                        tor_proto::stream::IncomingStreamRequest::Begin(b)
                            if b.port().get() == crate::direct::PORT
                    );
                    if !wanted {
                        let _ = request
                            .reject(tor_cell::relaycell::msg::End::new_with_reason(
                                tor_cell::relaycell::msg::EndReason::DONE,
                            ))
                            .await;
                        return;
                    }
                    if let Ok(stream) = request
                        .accept(tor_cell::relaycell::msg::Connected::new_empty())
                        .await
                    {
                        let _ = accept.try_send(Box::new(stream));
                    }
                });
            }
        });
        Ok(OnionHost {
            address,
            task,
            service,
        })
    }

    /// Where Arti keeps state (for tidying old onion keys).
    pub fn state_dir(&self) -> PathBuf {
        self.dir.join("state")
    }
}
