//! TLS for `std/net/tls.amy`: what arrived goes in and what is to be sent comes out. Nothing in here reads, writes or waits for a
//! connection, so light tasks can use it like any other. `build.rs` of `amy_driver` puts it into the compiler as a library, which
//! only the programs get that use it.
//!
//! Certificates are always checked, as the system does it, and there is no option against that.
use rustls::client::{ClientConfig, UnbufferedClientConnection};
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::{CertificateDer, ServerName, pem::PemObject};
use rustls::unbuffered::{ConnectionState, EncodeError, EncryptError, InsufficientSizeError, UnbufferedStatus};
use rustls::{CertificateError, Error, NamedGroup, OtherError};
use rustls_platform_verifier::Verifier;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// The client's side of a connection. One task at a time uses it.
pub struct Session {
    tls: Option<UnbufferedClientConnection>,
    /// What has to be sent before anything else: the handshake, new keys, or the end.
    out: Vec<u8>,
    problem: String,
    /// Whether the certificate is the problem.
    refused: bool,
}

/// What `amy_tls_take` returns. The same numbers as in `std/net/tls.amy`.
const FAILED: i32 = -1;
const BEGINS: i32 = 0;
const OPEN: i32 = 1;
const OVER: i32 = 2;

/// The settings for each list of certificates that is trusted besides those of the system. What makes the next connection to
/// a server faster is kept in there.
fn settings(more: &[u8]) -> Result<Arc<ClientConfig>, String> {
    static ALL: OnceLock<Mutex<HashMap<Vec<u8>, Arc<ClientConfig>>>> = OnceLock::new();
    // Linux reads all certificates of the system here. Whoever comes meanwhile would do the same, so it waits.
    let mut all = ALL.get_or_init(Mutex::default).lock().expect("nothing panics here");
    if let Some(known) = all.get(more) {
        return Ok(known.clone());
    }
    let mut provider = aws_lc_rs::default_provider();
    // As browsers do: first what quantum computers cannot break, then the fastest. The usual second one takes five times as long.
    provider.kx_groups.sort_by_key(|group| match group.name() {
        NamedGroup::X25519MLKEM768 => 0,
        NamedGroup::X25519 => 1,
        _ => 2,
    });
    let provider = Arc::new(provider);
    let trusted: Vec<_> = CertificateDer::pem_slice_iter(more).collect::<Result<_, _>>().map_err(|e| format!("the certificates to trust cannot be read: {e}"))?;
    if trusted.is_empty() && !more.is_empty() {
        return Err("there is no certificate in what should be trusted".into());
    }
    let checks = Verifier::new_with_extra_roots(trusted, provider.clone()).map_err(|e| e.to_string())?;
    let builder = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().map_err(|e| e.to_string())?;
    // This is what rustls calls each verifier that it does not bring itself. The one here asks the system.
    let mut made = builder.dangerous().with_custom_certificate_verifier(Arc::new(checks)).with_no_client_auth();
    made.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(all.entry(more.to_vec()).or_insert(Arc::new(made)).clone())
}

/// # Safety
/// `from` has `length` bytes that nobody changes meanwhile.
unsafe fn bytes<'a>(from: *const u8, length: i64) -> &'a [u8] {
    if length == 0 { &[] } else { unsafe { std::slice::from_raw_parts(from, length as usize) } }
}

/// Begins a connection to the server `host`. `amy_tls_take` says what is wrong, if anything is.
///
/// # Safety
/// Both texts are as long as it says.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn amy_tls_start(host: *const u8, host_length: i64, more: *const u8, more_length: i64) -> *mut Session {
    let (host, more) = unsafe { (bytes(host, host_length), bytes(more, more_length)) };
    let begun = settings(more).and_then(|settings| {
        let host = ServerName::try_from(host).map_err(|_| "this is no name of a server".to_string())?.to_owned();
        UnbufferedClientConnection::new(settings, host).map_err(|e| e.to_string())
    });
    let (tls, problem) = match begun {
        Ok(tls) => (Some(tls), String::new()),
        Err(problem) => (None, problem),
    };
    Box::into_raw(Box::new(Session { tls, out: Vec::new(), problem, refused: false }))
}

/// # Safety
/// `session` is from `amy_tls_start`, and nobody uses it any more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn amy_tls_free(session: *mut Session) {
    drop(unsafe { Box::from_raw(session) });
}

/// Takes what arrived from the server, of which `used` says how much is done with. The rest is needed again, with more behind it.
/// Writes what it means to `to`, which has as much room as arrived, and says in `count` how much that is.
///
/// # Safety
/// `from` and `to` have `length` bytes each, and nothing in common.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn amy_tls_take(session: &mut Session, from: *mut u8, length: i64, to: *mut u8, used: &mut i64, count: &mut i64) -> i32 {
    let (mut at, mut made) = (0, 0);
    let arrived = if length == 0 { &mut [][..] } else { unsafe { std::slice::from_raw_parts_mut(from, length as usize) } };
    let state = session.take(arrived, &mut at, |plain| {
        // What is encrypted is always longer than what it means.
        assert!(made + plain.len() <= length as usize);
        unsafe { std::ptr::copy_nonoverlapping(plain.as_ptr(), to.add(made), plain.len()) };
        made += plain.len();
    });
    (*used, *count) = (at as i64, made as i64);
    state.unwrap_or_else(|error| {
        session.refused = matches!(error, Error::InvalidCertificate(_) | Error::NoCertificatesPresented);
        session.problem = match error {
            Error::InvalidCertificate(why) => reason(&why),
            other => other.to_string(),
        };
        session.warn();
        FAILED
    })
}

/// Why a certificate is refused, for people.
fn reason(why: &CertificateError) -> String {
    match why {
        CertificateError::Expired | CertificateError::ExpiredContext { .. } => "it has expired".into(),
        CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => "it is for another server".into(),
        CertificateError::UnknownIssuer => "nobody that this computer trusts has signed it".into(),
        CertificateError::Revoked => "it was revoked".into(),
        // What the system says.
        CertificateError::Other(OtherError(why)) => why.to_string(),
        other => other.to_string(),
    }
}

impl Session {
    fn take(&mut self, arrived: &mut [u8], at: &mut usize, mut give: impl FnMut(&[u8])) -> Result<i32, Error> {
        let Some(tls) = &mut self.tls else { return Ok(FAILED) };
        loop {
            let UnbufferedStatus { mut discard, state } = tls.process_tls_records(&mut arrived[*at..]);
            let now = match state? {
                ConnectionState::ReadTraffic(mut records) => {
                    while let Some(record) = records.next_record() {
                        let record = record?;
                        discard += record.discard;
                        give(record.payload);
                    }
                    None
                }
                ConnectionState::EncodeTlsData(mut data) => {
                    encode(&mut self.out, |room| data.encode(room));
                    None
                }
                ConnectionState::TransmitTlsData(data) => {
                    data.done();
                    None
                }
                ConnectionState::WriteTraffic(_) => Some(OPEN),
                ConnectionState::PeerClosed | ConnectionState::Closed => Some(OVER),
                _ => Some(BEGINS),
            };
            *at += discard;
            if let Some(now) = now {
                return Ok(now);
            }
        }
    }

    /// After a mistake, tells the server what it was.
    fn warn(&mut self) {
        let Some(tls) = &mut self.tls else { return };
        while let UnbufferedStatus { state: Ok(ConnectionState::EncodeTlsData(mut data)), .. } = tls.process_tls_records(&mut []) {
            encode(&mut self.out, |room| data.encode(room));
        }
    }
}

/// Adds to `out` what `write` puts into the room that it gets, which it asks for if that is too little.
fn encode(out: &mut Vec<u8>, mut write: impl FnMut(&mut [u8]) -> Result<usize, EncodeError>) {
    let start = out.len();
    loop {
        match write(&mut out[start..]) {
            Ok(size) => return out.truncate(start + size),
            Err(EncodeError::InsufficientSize(InsufficientSizeError { required_size })) => out.resize(start + required_size, 0),
            Err(EncodeError::AlreadyEncoded) => return out.truncate(start),
        }
    }
}

/// Encrypts a text into `to`, and returns how long that is, or -1 if it does not fit there or nothing can be sent.
///
/// # Safety
/// `from` has `length` bytes, and `to` has `room`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn amy_tls_put(session: &mut Session, from: *const u8, length: i64, to: *mut u8, room: i64) -> i64 {
    let (text, room) = unsafe { (bytes(from, length), std::slice::from_raw_parts_mut(to, room as usize)) };
    let Some(tls) = &mut session.tls else { return -1 };
    let made: Result<usize, EncryptError> = match tls.process_tls_records(&mut []).state {
        Ok(ConnectionState::WriteTraffic(mut data)) => data.encrypt(text, room),
        _ => return -1,
    };
    made.map_or(-1, |size| size as i64)
}

/// Prepares to tell the server that nothing more comes.
#[unsafe(no_mangle)]
pub extern "C" fn amy_tls_end(session: &mut Session) {
    let Some(tls) = &mut session.tls else { return };
    if let Ok(ConnectionState::WriteTraffic(mut data)) = tls.process_tls_records(&mut []).state {
        // Two bytes, and what encrypting adds.
        let mut room = [0; 64];
        let size = data.queue_close_notify(&mut room).unwrap_or(0);
        session.out.extend_from_slice(&room[..size]);
    }
}

/// What has to be sent now. It is there until `amy_tls_sent`.
#[unsafe(no_mangle)]
pub extern "C" fn amy_tls_out(session: &Session, length: &mut i64) -> *const u8 {
    *length = session.out.len() as i64;
    session.out.as_ptr()
}

/// All of that was sent. Hardly any connection has something like this again, so its memory goes too.
#[unsafe(no_mangle)]
pub extern "C" fn amy_tls_sent(session: &mut Session) {
    session.out = Vec::new();
}

/// What went wrong. It is there for as long as the session.
#[unsafe(no_mangle)]
pub extern "C" fn amy_tls_problem(session: &Session, length: &mut i64, refused: &mut bool) -> *const u8 {
    (*length, *refused) = (session.problem.len() as i64, session.refused);
    session.problem.as_ptr()
}
