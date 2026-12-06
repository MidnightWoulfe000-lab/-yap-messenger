//! The ntfy listener against a tiny fake server on localhost (plain TCP, no Tor, no network).

use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use yap_internet::{
    client::{Connector, Io},
    push::listen_once,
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

/// Answers one request with the given lines (sent one at a time), then holds the connection open.
async fn serve(
    lines: Vec<&'static str>,
    status: &'static str,
) -> (u16, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = vec![0u8; 2048];
        let n = socket.read(&mut buf).await.unwrap();
        let request = String::from_utf8_lossy(&buf[..n]).into_owned();
        socket
            .write_all(
                format!("HTTP/1.0 {status}\r\nContent-Type: application/x-ndjson\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        for line in lines {
            socket.write_all(line.as_bytes()).await.unwrap();
            socket.write_all(b"\n").await.unwrap();
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
        request
    });
    (port, task)
}

#[tokio::test]
async fn a_message_after_open_and_keepalive_ends_the_wait() {
    let (port, task) = serve(
        vec![
            r#"{"id":"o1","event":"open"}"#,
            r#"{"id":"k1","event":"keepalive"}"#,
            r#"{"id":"m1","event":"message","message":"triggered"}"#,
        ],
        "200 OK",
    )
    .await;
    let url = format!("https://127.0.0.1:{port}/topic12345");
    let got = listen_once(&Local, &url, "1700000000", Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(got.as_deref(), Some("m1"));
    let request = task.await.unwrap();
    assert!(request.starts_with("GET /topic12345/json?since=1700000000 HTTP/1.0\r\n"));
}

#[tokio::test]
async fn quiet_streams_give_nothing_and_errors_are_errors() {
    let (port, _task) = serve(
        vec![
            r#"{"id":"o1","event":"open"}"#,
            r#"{"id":"k1","event":"keepalive"}"#,
        ],
        "200 OK",
    )
    .await;
    let url = format!("https://127.0.0.1:{port}/t");
    let got = listen_once(&Local, &url, "abc", Duration::from_millis(600))
        .await
        .unwrap();
    assert_eq!(got, None);

    let (port, _task) = serve(vec![], "404 Not Found").await;
    let url = format!("https://127.0.0.1:{port}/t");
    let err = listen_once(&Local, &url, "abc", Duration::from_secs(3))
        .await
        .unwrap_err();
    assert!(err.contains("404") && !err.contains("127.0.0.1"));

    assert!(
        listen_once(
            &Local,
            "https://127.0.0.1:1/t",
            "bad since!",
            Duration::from_secs(1)
        )
        .await
        .is_err()
    );
}
