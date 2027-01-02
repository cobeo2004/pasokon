use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use pasokon::daemon::SpaceStatus;
use pasokon_core::ErrorCode;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::crypto::aws_lc_rs;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use crate::support::{Harness, TOKEN, mock_calls, mock_with_token};

#[test]
fn create_over_https_trusts_the_test_ca_and_refuses_otherwise() {
    if std::env::var_os("PASOKON_REMOTE_TLS_CHILD").is_some() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(child_body());
        return;
    }
    let dir = tempfile::tempdir().expect("temp dir");
    write_certs(dir.path());
    let trusted = run_child("trusted", dir.path(), true);
    assert!(
        trusted.status.success(),
        "trusted child failed: stdout={} stderr={}",
        String::from_utf8_lossy(&trusted.stdout),
        String::from_utf8_lossy(&trusted.stderr)
    );
    let untrusted = run_child("untrusted", dir.path(), false);
    assert!(
        untrusted.status.success(),
        "untrusted child failed: stdout={} stderr={}",
        String::from_utf8_lossy(&untrusted.stdout),
        String::from_utf8_lossy(&untrusted.stderr)
    );
}

fn run_child(mode: &str, dir: &Path, trusted: bool) -> std::process::Output {
    let mut command = Command::new(std::env::current_exe().expect("current test binary"));
    command
        .arg("--exact")
        .arg("tls::create_over_https_trusts_the_test_ca_and_refuses_otherwise")
        .arg("--nocapture")
        .env("PASOKON_REMOTE_TLS_CHILD", mode)
        .env("PASOKON_REMOTE_TLS_DIR", dir)
        .env_remove("SSL_CERT_DIR");
    if trusted {
        command.env("SSL_CERT_FILE", dir.join("ca.pem"));
    } else {
        command.env_remove("SSL_CERT_FILE");
    }
    command.output().expect("run child test")
}

fn write_certs(dir: &Path) {
    let mut ca = rcgen::CertificateParams::new(Vec::<String>::new()).expect("ca params");
    ca.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    ca.key_usages = vec![rcgen::KeyUsagePurpose::KeyCertSign];
    let ca_key = rcgen::KeyPair::generate().expect("ca key");
    let ca_cert = ca.self_signed(&ca_key).expect("ca cert");
    let issuer = rcgen::Issuer::new(ca, ca_key);
    let mut leaf = rcgen::CertificateParams::new(Vec::<String>::new()).expect("leaf params");
    leaf.subject_alt_names
        .push(rcgen::SanType::IpAddress(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    let leaf_key = rcgen::KeyPair::generate().expect("leaf key");
    let leaf_cert = leaf.signed_by(&leaf_key, &issuer).expect("leaf cert");
    std::fs::write(dir.join("ca.pem"), ca_cert.pem()).expect("write ca");
    std::fs::write(dir.join("leaf.der"), leaf_cert.der()).expect("write leaf");
    std::fs::write(dir.join("key.der"), leaf_key.serialize_der()).expect("write key");
}

async fn child_body() {
    let mode = std::env::var("PASOKON_REMOTE_TLS_CHILD").expect("mode");
    let dir = std::env::var("PASOKON_REMOTE_TLS_DIR").expect("cert dir");
    let h = Harness::start().await;
    let mock = mock_with_token(TOKEN).await;
    let cert = std::fs::read(Path::new(&dir).join("leaf.der")).expect("leaf");
    let key = std::fs::read(Path::new(&dir).join("key.der")).expect("key");
    let (port, forwarded) = tls_front(cert, key, mock.addr).await;
    let url = format!("https://127.0.0.1:{port}");
    if mode == "trusted" {
        let id = h
            .hub
            .create_remote("Remote", None, &url, TOKEN)
            .await
            .expect("create over https");
        assert_eq!(h.status(id), SpaceStatus::Running);
        assert!(forwarded.load(Ordering::SeqCst) > 0);
        assert!(mock_calls(&mock) > 0);
    } else {
        let error = h
            .hub
            .create_remote("Remote", None, &url, TOKEN)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::BackendFailed);
        assert_eq!(error.message, "The computer is not answering.");
        assert_eq!(forwarded.load(Ordering::SeqCst), 0);
        assert_eq!(mock_calls(&mock), 0, "the server saw the token");
    }
}

async fn tls_front(
    cert_der: Vec<u8>,
    key_der: Vec<u8>,
    upstream: SocketAddr,
) -> (u16, Arc<AtomicU64>) {
    let cert = CertificateDer::from(cert_der);
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der));
    let config = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .expect("server config");
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let forwarded = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&forwarded);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let acceptor = acceptor.clone();
            let counter = Arc::clone(&counter);
            tokio::spawn(async move {
                let Ok(tls) = acceptor.accept(stream).await else {
                    return;
                };
                let Ok(upstream) = TcpStream::connect(upstream).await else {
                    return;
                };
                relay(tls, upstream, counter).await;
            });
        }
    });
    (port, forwarded)
}

async fn relay(
    tls: tokio_rustls::server::TlsStream<TcpStream>,
    upstream: TcpStream,
    counter: Arc<AtomicU64>,
) {
    let (mut tr, mut tw) = tokio::io::split(tls);
    let (mut ur, mut uw) = upstream.into_split();
    let up = tokio::spawn(async move {
        let mut buf = [0u8; 8192];
        loop {
            match tr.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    counter.fetch_add(n as u64, Ordering::SeqCst);
                    if uw.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            }
        }
    });
    let down = tokio::spawn(async move {
        let mut buf = [0u8; 8192];
        loop {
            match ur.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tw.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            }
        }
    });
    let _ = tokio::join!(up, down);
}
