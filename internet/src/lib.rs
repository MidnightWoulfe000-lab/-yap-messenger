//! Internet v2, stage 1 (docs/proposals/internet-v2-stage1.md): held-for-later messages.
//!
//! A sealed envelope becomes a Nostr event on a few public relays, reached through Tor; the
//! friend's phone collects it when it is online. Nothing here reads or makes cryptography: the
//! envelopes are the ones the endpoint already seals, and the only keys made are the throwaway
//! signing keys Nostr events need.

pub mod client;
pub mod direct;
pub mod event;
pub mod health;
pub mod push;
pub mod relays;
pub mod tor;

pub use client::{
    Client, Connector, LabelResult, LiveLabelState, LivePoll, LiveSubscription, Observer,
    OnionProbe, PostProgress, PostReport, Refusal, Timeouts, WARM_IDLE,
};
pub use tor::{OnionHost, TorConnector};

/// The client the app uses: Tor, the built-in relay list, the default timeouts.
pub fn tor_client(dir: std::path::PathBuf) -> Result<Client<TorConnector>, String> {
    Ok(Client::with_onions(
        TorConnector::new(dir)?,
        relays::RELAYS.iter().map(|r| (*r).to_owned()).collect(),
        Timeouts::default(),
        relays::ONIONS
            .iter()
            .map(|(clear, onion)| ((*clear).to_owned(), (*onion).to_owned()))
            .collect(),
    ))
}
