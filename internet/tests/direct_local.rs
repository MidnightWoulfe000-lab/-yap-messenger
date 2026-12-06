//! The direct hand-over and the wake-up POST over plain local sockets: no Tor, no network.
//! The same code runs over Tor in the app; here the connector is a TCP socket.

use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use yap_internet::{
    client::{Connector, Io},
    direct::{self, Limits, RateWindow},
    push,
    relays::Address,
};

struct Local;

impl Connector for Local {
    type Isolation = ();
    fn isolation(&self) {}
    async fn connect(&self, address: &Address, _: &()) -> Result<Box<dyn Io>, String> {
        let tcp = TcpStream::connect((address.host.as_str(), address.port))
            .await
            .map_err(|e| e.to_string())?;
        Ok(Box::new(tcp))
    }
}

type Taken = Arc<Mutex<Vec<Vec<u8>>>>;

/// A server on a local port. `accept` decides what the "host" says about each envelope.
async fn server(limits: Limits, accept: bool) -> (Address, Taken) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let taken: Taken = Arc::default();
    let window = Arc::new(RateWindow::default());
    let limits = Arc::new(limits);
    let store = taken.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let (store, window, limits) = (store.clone(), window.clone(), limits.clone());
            tokio::spawn(async move {
                direct::serve(tcp, &limits, &window, |envelope| {
                    let store = store.clone();
                    async move {
                        if accept {
                            store.lock().unwrap().push(envelope);
                        }
                        accept
                    }
                })
                .await;
            });
        }
    });
    (
        Address {
            host: "127.0.0.1".into(),
            port,
            tls: false,
        },
        taken,
    )
}

const SHORT: Duration = Duration::from_secs(2);

fn envelope(n: u8) -> Vec<u8> {
    vec![n; 300]
}

#[tokio::test]
async fn an_envelope_is_handed_over_and_the_host_gets_exactly_it() {
    let (address, taken) = server(Limits::default(), true).await;
    let ok = direct::send(&Local, &address, &envelope(1), SHORT, SHORT)
        .await
        .unwrap();
    assert!(ok);
    assert_eq!(*taken.lock().unwrap(), vec![envelope(1)]);
}

#[tokio::test]
async fn a_host_that_does_not_take_it_gives_a_refusal() {
    let (address, taken) = server(Limits::default(), false).await;
    let ok = direct::send(&Local, &address, &envelope(2), SHORT, SHORT)
        .await
        .unwrap();
    assert!(!ok);
    assert!(taken.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_slow_host_is_refused_after_the_hand_over_time() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let limits = Limits {
        handover: Duration::from_millis(200),
        ..Limits::default()
    };
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let window = RateWindow::default();
        direct::serve(tcp, &limits, &window, |_| async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            true
        })
        .await;
    });
    let address = Address {
        host: "127.0.0.1".into(),
        port,
        tls: false,
    };
    let ok = direct::send(&Local, &address, &envelope(3), SHORT, SHORT)
        .await
        .unwrap();
    assert!(!ok);
}

#[tokio::test]
async fn too_big_or_too_small_envelopes_are_not_sent_or_are_refused() {
    let (address, taken) = server(Limits::default(), true).await;
    // The client refuses to send them at all.
    assert!(
        direct::send(&Local, &address, &vec![0u8; 65_537], SHORT, SHORT)
            .await
            .is_err()
    );
    assert!(
        direct::send(&Local, &address, &[0u8; 10], SHORT, SHORT)
            .await
            .is_err()
    );
    // A rude client that sends a huge length is answered with a refusal, and nothing is read.
    let mut tcp = TcpStream::connect((address.host.as_str(), address.port))
        .await
        .unwrap();
    tcp.write_all(&(10_000_000u32).to_be_bytes()).await.unwrap();
    let mut answer = [9u8; 1];
    tcp.read_exact(&mut answer).await.unwrap();
    assert_eq!(answer[0], direct::REFUSED);
    assert!(taken.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_connection_is_limited_and_the_minute_is_limited() {
    // Two per connection: a third on the same connection gets nothing.
    let limits = Limits {
        per_connection: 2,
        per_minute: 3,
        ..Limits::default()
    };
    let (address, taken) = server(limits, true).await;
    let mut tcp = TcpStream::connect((address.host.as_str(), address.port))
        .await
        .unwrap();
    for n in 0..2 {
        assert!(
            direct::hand_over(&mut tcp, &envelope(n), SHORT)
                .await
                .unwrap()
        );
    }
    assert!(
        direct::hand_over(&mut tcp, &envelope(9), SHORT)
            .await
            .is_err(),
        "the server closed the connection after two"
    );
    // One more connection takes the third of the minute; the fourth is refused.
    assert!(
        direct::send(&Local, &address, &envelope(5), SHORT, SHORT)
            .await
            .unwrap()
    );
    assert!(
        !direct::send(&Local, &address, &envelope(6), SHORT, SHORT)
            .await
            .unwrap()
    );
    assert_eq!(taken.lock().unwrap().len(), 3);
}

#[tokio::test]
async fn a_silent_connection_is_closed_after_the_idle_time() {
    let limits = Limits {
        idle: Duration::from_millis(200),
        ..Limits::default()
    };
    let (address, _) = server(limits, true).await;
    let mut tcp = TcpStream::connect((address.host.as_str(), address.port))
        .await
        .unwrap();
    let mut rest = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(3), tcp.read_to_end(&mut rest)).await;
    assert!(read.is_ok(), "the server closed the idle connection");
}

#[tokio::test]
async fn the_wake_up_is_an_empty_post_and_the_status_comes_back() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen: Arc<Mutex<String>> = Arc::default();
    let store = seen.clone();
    tokio::spawn(async move {
        let (mut tcp, _) = listener.accept().await.unwrap();
        let mut buf = vec![0u8; 2048];
        let n = tcp.read(&mut buf).await.unwrap();
        *store.lock().unwrap() = String::from_utf8_lossy(&buf[..n]).into_owned();
        tcp.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
    });
    let status = push::post_empty(&Local, &format!("https://127.0.0.1:{port}/up42?x=1"), SHORT)
        .await
        .unwrap();
    assert_eq!(status, 200);
    let request = seen.lock().unwrap().clone();
    assert!(request.starts_with("POST /up42?x=1 HTTP/1.1\r\n"));
    assert!(request.contains("Content-Length: 0\r\n"));
    assert!(request.ends_with("\r\n\r\n"), "no body");
}

#[tokio::test]
async fn a_push_service_that_never_answers_times_out() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (_tcp, _) = listener.accept().await.unwrap();
        tokio::time::sleep(Duration::from_secs(10)).await;
    });
    let r = push::post_empty(
        &Local,
        &format!("https://127.0.0.1:{port}/x"),
        Duration::from_millis(300),
    )
    .await;
    assert!(r.is_err());
}
