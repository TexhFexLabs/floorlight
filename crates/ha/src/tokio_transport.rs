//! Native WebSocket transport for the sans-io [`HaClient`](crate::HaClient): connects with
//! `tokio-tungstenite`, `ws://` or `wss://` (rustls with the platform verifier plus an
//! optional custom CA). Only built with the `tokio` feature, never for wasm.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rustls::ClientConfig;
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

/// The shared TLS client configuration.
pub type TlsConfig = Arc<ClientConfig>;

/// An open socket to Home Assistant.
pub type HaSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Connecting (TCP, TLS and the WebSocket upgrade) must finish within this time.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("the custom CA file contains no usable PEM certificate")]
    NoCaCertificate,
    #[error("the custom CA file is not valid PEM: {0}")]
    BadCaPem(String),
    #[error("TLS setup failed: {0}")]
    Tls(String),
    #[error("connecting to Home Assistant timed out after {}s", CONNECT_TIMEOUT.as_secs())]
    Timeout,
    #[error("connecting to Home Assistant failed: {0}")]
    Connect(String),
}

/// The crypto provider used everywhere: `ring` (no C toolchain beyond `cc`, cross-builds
/// to aarch64 cleanly; ADR 0031 addendum 3).
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Builds the TLS client configuration: platform roots plus the certificates in
/// `extra_ca_pem` (the contents of a PEM file), if given.
pub fn tls_config(extra_ca_pem: Option<&[u8]>) -> Result<TlsConfig, TransportError> {
    let extra: Vec<CertificateDer<'static>> = match extra_ca_pem {
        None => Vec::new(),
        Some(pem) => {
            let certs = CertificateDer::pem_slice_iter(pem)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| TransportError::BadCaPem(e.to_string()))?;
            if certs.is_empty() {
                return Err(TransportError::NoCaCertificate);
            }
            certs
        }
    };
    let provider = provider();
    let verifier =
        rustls_platform_verifier::Verifier::new_with_extra_roots(extra, provider.clone())
            .map_err(|e| TransportError::Tls(e.to_string()))?;
    let cfg = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| TransportError::Tls(e.to_string()))?
        .dangerous() // a custom verifier, not a disabled one: the platform verifier
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

/// Opens a WebSocket to `url`. `wss://` URLs use `tls`; `ws://` ignores it.
pub async fn connect(url: &str, tls: &TlsConfig) -> Result<HaSocket, TransportError> {
    let connector = if url.starts_with("wss://") {
        Connector::Rustls(tls.clone())
    } else {
        Connector::Plain
    };
    let fut = tokio_tungstenite::connect_async_tls_with_config(url, None, true, Some(connector));
    match tokio::time::timeout(CONNECT_TIMEOUT, fut).await {
        Err(_) => Err(TransportError::Timeout),
        Ok(Err(e)) => Err(TransportError::Connect(e.to_string())),
        Ok(Ok((socket, _response))) => Ok(socket),
    }
}

/// What the socket delivered.
#[derive(Debug)]
pub enum Received {
    Text(String),
    /// The peer closed the socket or it failed; the socket is unusable.
    Closed,
}

/// Waits for the next text frame. Control frames are handled inside tungstenite (pongs
/// are queued and flushed with the next read or write); binary frames are ignored.
pub async fn recv(socket: &mut HaSocket) -> Received {
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(t))) => return Received::Text(t.as_str().to_owned()),
            Some(Ok(Message::Close(_))) | None => return Received::Closed,
            Some(Ok(_)) => {}
            Some(Err(e)) => {
                tracing::debug!(error = %e, "Home Assistant socket failed");
                return Received::Closed;
            }
        }
    }
}

/// Sends one text frame. An error means the socket is unusable.
pub async fn send(socket: &mut HaSocket, text: String) -> Result<(), TransportError> {
    socket
        .send(Message::Text(text.into()))
        .await
        .map_err(|e| TransportError::Connect(e.to_string()))
}

/// Closes the socket politely; errors are irrelevant at this point.
pub async fn close(mut socket: HaSocket) {
    let _ = tokio::time::timeout(Duration::from_millis(500), socket.close(None)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    const CA: &[u8] = include_bytes!("../tests/fixtures/test-ca.pem");

    #[test]
    fn tls_config_without_extra_ca() {
        tls_config(None).unwrap();
    }

    #[test]
    fn tls_config_with_custom_ca() {
        tls_config(Some(CA)).unwrap();
    }

    #[test]
    fn empty_ca_file_is_rejected() {
        assert!(matches!(
            tls_config(Some(b"not a certificate\n")),
            Err(TransportError::NoCaCertificate)
        ));
    }

    #[test]
    fn broken_pem_is_rejected() {
        let broken = b"-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----\n";
        assert!(matches!(
            tls_config(Some(broken)),
            Err(TransportError::BadCaPem(_))
        ));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn refused_connection_is_an_error() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        drop(l);
        let tls = tls_config(None).unwrap();
        let r = connect(&format!("ws://127.0.0.1:{port}/api/websocket"), &tls).await;
        assert!(matches!(r, Err(TransportError::Connect(_))));
    }
}
