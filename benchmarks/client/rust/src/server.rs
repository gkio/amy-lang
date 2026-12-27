//! What the clients talk to: `server FOLDER` listens on two free ports, without and with encryption, prints them, and puts the
//! certificate to trust into the folder. `/small` is 1 KB, and `/large/N` N megabytes.
use rustls::ServerConfig;
use rustls::pki_types::PrivatePkcs8KeyDer;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

async fn serve(mut stream: impl AsyncRead + AsyncWrite + Unpin) {
    let small = format!("HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ncontent-length: 1024\r\n\r\n{}", "x".repeat(1024));
    let piece = vec![b'x'; 1 << 16];
    let (mut text, mut room) = (Vec::new(), [0; 4096]);
    loop {
        while let Some(end) = text.windows(4).position(|part| part == b"\r\n\r\n") {
            let megabytes: Option<usize> = text.strip_prefix(b"GET /large/").map(|rest| rest.iter().take_while(|b| b.is_ascii_digit()).fold(0, |n, b| n * 10 + (b - b'0') as usize));
            text.drain(..end + 4);
            let sent = match megabytes {
                None => stream.write_all(small.as_bytes()).await,
                Some(count) => {
                    let mut sent = stream.write_all(format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n", count << 20).as_bytes()).await;
                    for _ in 0..count * 16 {
                        sent = sent.and(stream.write_all(&piece).await);
                    }
                    sent
                }
            };
            if sent.and(stream.flush().await).is_err() {
                return;
            }
        }
        match stream.read(&mut room).await {
            Ok(0) | Err(_) => return,
            Ok(count) => text.extend_from_slice(&room[..count]),
        }
    }
}

#[tokio::main]
async fn main() {
    let mut authority = rcgen::CertificateParams::default();
    // With the same name as the other, that one would look as if it had signed itself.
    authority.distinguished_name.push(rcgen::DnType::CommonName, "Benchmark");
    authority.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let authority_key = rcgen::KeyPair::generate().unwrap();
    let authority = authority.self_signed(&authority_key).unwrap();
    std::fs::write(format!("{}/cert.pem", std::env::args().nth(1).unwrap()), authority.pem()).unwrap();
    let mut about = rcgen::CertificateParams::new(vec!["localhost".into()]).unwrap();
    // macOS takes none that is good for longer than 825 days.
    about.not_before = rcgen::date_time_ymd(2026, 6, 1);
    about.not_after = rcgen::date_time_ymd(2028, 6, 1);
    about.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    let key = rcgen::KeyPair::generate().unwrap();
    let certificate = about.signed_by(&key, &authority, &authority_key).unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = ServerConfig::builder_with_provider(provider).with_safe_default_protocol_versions().unwrap().with_no_client_auth().with_single_cert(vec![certificate.der().clone()], PrivatePkcs8KeyDer::from(key.serialize_der()).into()).unwrap();
    let (plain, secure) = (TcpListener::bind("127.0.0.1:0").await.unwrap(), TcpListener::bind("127.0.0.1:0").await.unwrap());
    println!("{} {}", plain.local_addr().unwrap().port(), secure.local_addr().unwrap().port());
    let acceptor = TlsAcceptor::from(Arc::new(config));
    tokio::spawn(async move {
        loop {
            let (stream, acceptor) = (secure.accept().await.unwrap().0, acceptor.clone());
            stream.set_nodelay(true).unwrap();
            tokio::spawn(async move {
                if let Ok(stream) = acceptor.accept(stream).await {
                    serve(stream).await;
                }
            });
        }
    });
    loop {
        let stream = plain.accept().await.unwrap().0;
        stream.set_nodelay(true).unwrap();
        tokio::spawn(serve(stream));
    }
}
