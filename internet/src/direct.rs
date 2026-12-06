//! Direct hand-over of one sealed envelope between two phones (stage 2, section 3).
//!
//! The wire format is deliberately tiny and carries no cryptography of its own: Tor protects the
//! stream, and the envelope is already sealed. The client sends `[len: 4 bytes, big endian]
//! [envelope]`; the server answers one byte: [`TAKEN`] once the host has accepted the envelope
//! into custody (or already had it), [`REFUSED`] otherwise.
//!
//! A frame whose length is zero is a keep-alive: the server ignores it and does not answer. A phone
//! sends one after connecting early ("warming up"), so the Tor circuit and the friend's descriptor
//! are ready before there is anything to send. At most [`MAX_KEEPALIVES`] are allowed on one
//! connection.
//!
//! Everything here is generic over the byte stream, so it is tested on a local socket without Tor.

use crate::client::{Connector, Io};
use crate::relays::Address;
use std::{
    collections::VecDeque,
    future::Future,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The largest sealed envelope (the same limit as everywhere else).
pub const MAX_ENVELOPE: usize = 65_536;
/// The smallest thing that can be an envelope (its header is 75 bytes).
pub const MIN_ENVELOPE: usize = 76;
/// The answer byte: the host took the envelope into custody.
pub const TAKEN: u8 = 1;
/// The answer byte: refused (not ours, too big, over a limit, or the host could not take it).
pub const REFUSED: u8 = 0;
/// Keep-alive frames allowed on one connection before it is closed.
pub const MAX_KEEPALIVES: usize = 4;
/// The port every Yap onion service listens on (a virtual port: Tor never opens it locally).
pub const PORT: u16 = 5774;

/// What the server allows. A connection that goes over any of these is closed.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Envelopes on one connection.
    pub per_connection: usize,
    /// Envelopes across all connections in any one minute.
    pub per_minute: usize,
    /// Connections handled at the same time.
    pub connections: usize,
    /// Waiting for the next frame to start, or for the rest of a frame.
    pub idle: Duration,
    /// Waiting for the host to say whether it took an envelope.
    pub handover: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            per_connection: 8,
            per_minute: 120,
            connections: 8,
            idle: Duration::from_secs(30),
            handover: Duration::from_secs(15),
        }
    }
}

/// A sliding one-minute count of envelopes seen, shared by every connection.
#[derive(Default)]
pub struct RateWindow(Mutex<VecDeque<Instant>>);

impl RateWindow {
    /// True, and counts one, when fewer than `max` envelopes were seen in the last minute.
    pub fn allow(&self, max: usize) -> bool {
        self.allow_at(max, Instant::now())
    }

    pub fn allow_at(&self, max: usize, now: Instant) -> bool {
        let mut seen = self.0.lock().unwrap_or_else(|p| p.into_inner());
        while seen
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= Duration::from_secs(60))
        {
            seen.pop_front();
        }
        if seen.len() >= max {
            return false;
        }
        seen.push_back(now);
        true
    }
}

/// The bytes a client sends for one envelope.
pub fn frame(envelope: &[u8]) -> Result<Vec<u8>, String> {
    if !(MIN_ENVELOPE..=MAX_ENVELOPE).contains(&envelope.len()) {
        return Err("envelope size is not allowed".into());
    }
    let mut out = Vec::with_capacity(4 + envelope.len());
    out.extend_from_slice(&(envelope.len() as u32).to_be_bytes());
    out.extend_from_slice(envelope);
    Ok(out)
}

/// The bytes of a keep-alive frame.
pub fn keepalive_frame() -> [u8; 4] {
    [0; 4]
}

/// Reads one frame. `Ok(None)` when the peer closed cleanly before a frame began; `Ok(Some(vec![]))`
/// for a keep-alive. A length outside the allowed range is an error before any of the body is read.
pub async fn read_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
    idle: Duration,
) -> Result<Option<Vec<u8>>, String> {
    let mut head = [0u8; 4];
    match tokio::time::timeout(idle, reader.read(&mut head[..1])).await {
        Err(_) => return Err("idle".into()),
        Ok(Err(e)) => return Err(e.to_string()),
        Ok(Ok(0)) => return Ok(None),
        Ok(Ok(_)) => {}
    }
    let rest = async {
        reader.read_exact(&mut head[1..]).await?;
        let len = u32::from_be_bytes(head) as usize;
        if len == 0 {
            return Ok(Ok(Vec::new()));
        }
        if !(MIN_ENVELOPE..=MAX_ENVELOPE).contains(&len) {
            return Ok(Err("envelope size is not allowed".to_owned()));
        }
        let mut body = vec![0u8; len];
        reader.read_exact(&mut body).await?;
        Ok::<_, std::io::Error>(Ok(body))
    };
    match tokio::time::timeout(idle, rest).await {
        Err(_) => Err("idle".into()),
        Ok(Err(e)) => Err(e.to_string()),
        Ok(Ok(Err(e))) => Err(e),
        Ok(Ok(Ok(body))) => Ok(Some(body)),
    }
}

/// Serves one connection: reads envelopes and gives each to `handler`, which says whether the host
/// took it. Ends at the first problem, at the per-connection limit, or when the peer closes.
/// Returns how many envelopes were taken.
pub async fn serve<S, H, F>(mut io: S, limits: &Limits, window: &RateWindow, handler: H) -> usize
where
    S: AsyncRead + AsyncWrite + Unpin,
    H: Fn(Vec<u8>) -> F,
    F: Future<Output = bool>,
{
    let mut taken = 0;
    let mut keepalives = 0;
    let mut frames = 0;
    while frames < limits.per_connection {
        let envelope = match read_frame(&mut io, limits.idle).await {
            Ok(Some(e)) if e.is_empty() => {
                keepalives += 1;
                if keepalives > MAX_KEEPALIVES {
                    break;
                }
                continue;
            }
            Ok(Some(e)) => e,
            Ok(None) => break,
            Err(_) => {
                let _ = io.write_all(&[REFUSED]).await;
                break;
            }
        };
        frames += 1;
        let ok = window.allow(limits.per_minute)
            && matches!(
                tokio::time::timeout(limits.handover, handler(envelope)).await,
                Ok(true)
            );
        let wrote = io.write_all(&[if ok { TAKEN } else { REFUSED }]).await;
        if wrote.is_err() || io.flush().await.is_err() || !ok {
            break;
        }
        taken += 1;
    }
    let _ = io.shutdown().await;
    taken
}

/// Hands one envelope over on a connected stream. `Ok(true)` when the other phone took it.
pub async fn hand_over<S: AsyncRead + AsyncWrite + Unpin>(
    io: &mut S,
    envelope: &[u8],
    wait: Duration,
) -> Result<bool, String> {
    let bytes = frame(envelope)?;
    let work = async {
        io.write_all(&bytes).await?;
        io.flush().await?;
        let mut answer = [0u8; 1];
        io.read_exact(&mut answer).await?;
        Ok::<u8, std::io::Error>(answer[0])
    };
    match tokio::time::timeout(wait, work).await {
        Err(_) => Err("no answer in time".into()),
        Ok(Err(e)) => Err(e.to_string()),
        Ok(Ok(answer)) => Ok(answer == TAKEN),
    }
}

/// Connects to `address` through `connector` and hands one envelope over, on its own connection
/// and its own Tor circuit. `connect` limits opening the stream; `wait` the hand-over.
pub async fn send<C: Connector>(
    connector: &C,
    address: &Address,
    envelope: &[u8],
    connect: Duration,
    wait: Duration,
) -> Result<bool, String> {
    frame(envelope)?;
    connector.ready().await?;
    let isolation = connector.isolation();
    let mut io: Box<dyn Io> =
        match tokio::time::timeout(connect, connector.connect(address, &isolation)).await {
            Err(_) => return Err("connect timed out".into()),
            Ok(r) => r?,
        };
    let result = hand_over(&mut io, envelope, wait).await;
    let _ = io.shutdown().await;
    result
}

/// Connects to `address` and sends one keep-alive frame, so the circuit and the friend's
/// descriptor are ready for a later hand-over. Nothing is handed over and nothing is answered.
/// The open stream is returned: the caller keeps it for as long as it wants the connection
/// open, and shuts it down after.
pub async fn warm<C: Connector>(
    connector: &C,
    address: &Address,
    connect: Duration,
) -> Result<Box<dyn Io>, String> {
    connector.ready().await?;
    let isolation = connector.isolation();
    let mut io: Box<dyn Io> =
        match tokio::time::timeout(connect, connector.connect(address, &isolation)).await {
            Err(_) => return Err("connect timed out".into()),
            Ok(r) => r?,
        };
    let sent = async {
        io.write_all(&keepalive_frame()).await?;
        io.flush().await
    }
    .await;
    match sent {
        Ok(()) => Ok(io),
        Err(e) => {
            let _ = io.shutdown().await;
            Err(e.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_have_a_length_prefix_and_limits() {
        let e = vec![7u8; 100];
        let f = frame(&e).unwrap();
        assert_eq!(&f[..4], &100u32.to_be_bytes());
        assert_eq!(&f[4..], &e[..]);
        assert!(frame(&[0u8; 10]).is_err());
        assert!(frame(&vec![0u8; MAX_ENVELOPE + 1]).is_err());
        assert!(frame(&vec![0u8; MAX_ENVELOPE]).is_ok());
    }

    #[tokio::test]
    async fn a_frame_round_trips_and_a_bad_length_is_refused_before_the_body() {
        let e = vec![9u8; 500];
        let mut bytes = frame(&e).unwrap();
        let got = read_frame(&mut &bytes[..], Duration::from_secs(1))
            .await
            .unwrap();
        assert_eq!(got, Some(e));
        bytes[..4].copy_from_slice(&(MAX_ENVELOPE as u32 + 1).to_be_bytes());
        assert!(
            read_frame(&mut &bytes[..], Duration::from_secs(1))
                .await
                .is_err()
        );
        assert_eq!(
            read_frame(&mut &[][..], Duration::from_secs(1)).await,
            Ok(None)
        );
    }

    #[test]
    fn the_rate_window_slides() {
        let w = RateWindow::default();
        let t = Instant::now();
        assert!(w.allow_at(2, t));
        assert!(w.allow_at(2, t));
        assert!(!w.allow_at(2, t + Duration::from_secs(59)));
        assert!(w.allow_at(2, t + Duration::from_secs(61)));
    }

    #[tokio::test]
    async fn a_keepalive_reads_as_empty_and_is_ignored_by_the_server() {
        assert_eq!(
            read_frame(&mut &keepalive_frame()[..], Duration::from_secs(1)).await,
            Ok(Some(Vec::new()))
        );
        let (mut client, server) = tokio::io::duplex(4096);
        let window = RateWindow::default();
        let limits = Limits::default();
        let task =
            tokio::spawn(async move { serve(server, &limits, &window, |_| async { true }).await });
        client.write_all(&keepalive_frame()).await.unwrap();
        client.write_all(&keepalive_frame()).await.unwrap();
        let envelope = vec![5u8; 200];
        assert_eq!(
            hand_over(&mut client, &envelope, Duration::from_secs(2)).await,
            Ok(true)
        );
        client.shutdown().await.unwrap();
        assert_eq!(task.await.unwrap(), 1);
    }

    #[tokio::test]
    async fn too_many_keepalives_close_the_connection() {
        let (mut client, server) = tokio::io::duplex(4096);
        let window = RateWindow::default();
        let limits = Limits::default();
        let task =
            tokio::spawn(async move { serve(server, &limits, &window, |_| async { true }).await });
        for _ in 0..=MAX_KEEPALIVES {
            client.write_all(&keepalive_frame()).await.unwrap();
        }
        assert_eq!(task.await.unwrap(), 0);
        // The server has shut its side: reading gives end of stream, no answer byte.
        let mut buf = [0u8; 1];
        assert_eq!(client.read(&mut buf).await.unwrap(), 0);
    }
}
