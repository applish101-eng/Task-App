//! Sync transport for the native app: the Phase 4 protocol (TCP + TLS
//! 1.3, per-device self-signed certificate, fingerprint identity,
//! 6-digit pairing code, bidirectional op-delta exchange) ported to
//! blocking std threads — no async runtime in the native shell.
//!
//! Addressing is manual: the user types the other device's address —
//! a LAN IP, a Tailscale IP (100.x.x.x) or a MagicDNS name. Internet
//! reachability comes from that external overlay (see
//! docs/INTERNET_SYNC_PLAN.md); this module only moves encrypted op
//! deltas between two paired devices and never talks to any server
//! of ours.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::{Arc, Mutex};
use sutra_db::{Db, OpRecord};

pub const SYNC_PORT: u16 = 47474;

pub fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "LifeOS device".to_string())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub struct Identity {
    pub fingerprint: String,
    pub pairing_code: String,
    server_config: Arc<rustls::ServerConfig>,
    client_config: Arc<rustls::ClientConfig>,
}

/// State shared by the UI, the listener thread and sync sessions.
pub struct SyncShared {
    pub identity: Identity,
    pair_failures: Mutex<(u32, std::time::Instant)>,
    /// Bumped whenever a session applies remote ops, so the UI knows
    /// to reload its views.
    pub applied_counter: Mutex<u64>,
    /// True while a UI-initiated (manual) sync session is running, so
    /// the automatic coordinator does not open a second session to the
    /// same peer at the same time.
    session_busy: std::sync::atomic::AtomicBool,
}

/// Whether a manual sync session is currently in flight.
pub fn session_busy(shared: &SyncShared) -> bool {
    shared.session_busy.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn set_session_busy(shared: &SyncShared, busy: bool) {
    shared.session_busy.store(busy, std::sync::atomic::Ordering::SeqCst);
}

impl SyncShared {
    fn pairing_locked(&self) -> bool {
        if let Ok(g) = self.pair_failures.lock() {
            g.0 >= 5 && g.1.elapsed() < std::time::Duration::from_secs(60)
        } else {
            false
        }
    }
    fn note_pair_failure(&self) {
        if let Ok(mut g) = self.pair_failures.lock() {
            *g = (g.0 + 1, std::time::Instant::now());
        }
    }
    fn reset_pair_failures(&self) {
        if let Ok(mut g) = self.pair_failures.lock() {
            *g = (0, std::time::Instant::now());
        }
    }
    fn note_applied(&self) {
        if let Ok(mut c) = self.applied_counter.lock() {
            *c += 1;
        }
    }
    pub fn applied_count(&self) -> u64 {
        self.applied_counter.lock().map(|c| *c).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncOutcome {
    pub status: String, // "synced" | "needs_pairing"
    pub peer_device_id: String,
    pub peer_name: String,
    pub sent: usize,
    pub received: usize,
    pub conflicts: usize,
}

// ---- Identity / TLS -------------------------------------------------------

fn load_or_create_cert(tls_dir: &Path) -> (Vec<u8>, Vec<u8>) {
    let cert_path = tls_dir.join("cert.der");
    let key_path = tls_dir.join("key.der");
    if let (Ok(cert), Ok(key)) = (std::fs::read(&cert_path), std::fs::read(&key_path)) {
        return (cert, key);
    }
    let rcgen::CertifiedKey { cert, key_pair } =
        rcgen::generate_simple_self_signed(vec!["sutra.local".to_string()])
            .expect("certificate generation cannot fail with fixed inputs");
    let cert_der = cert.der().to_vec();
    let key_der = key_pair.serialize_der();
    let _ = std::fs::create_dir_all(tls_dir);
    let _ = std::fs::write(&cert_path, &cert_der);
    let _ = std::fs::write(&key_path, &key_der);
    (cert_der, key_der)
}

#[derive(Debug)]
struct AcceptAnyCert;

impl rustls::client::danger::ServerCertVerifier for AcceptAnyCert {
    // Trust in Sutra comes from pairing + fingerprint pinning at the
    // application layer, not from a CA — the presented certificate's
    // fingerprint is checked against the paired record before any data
    // moves. This verifier accepts the certificate so the handshake can
    // complete; it does NOT grant trust by itself.
    fn verify_server_cert(
        &self, _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>, _ocsp: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self, _message: &[u8], _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }
    fn verify_tls13_signature(
        &self, _message: &[u8], _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        vec![
            rustls::SignatureScheme::ECDSA_NISTP256_SHA256,
            rustls::SignatureScheme::ECDSA_NISTP384_SHA384,
            rustls::SignatureScheme::ED25519,
            rustls::SignatureScheme::RSA_PSS_SHA256,
            rustls::SignatureScheme::RSA_PSS_SHA384,
            rustls::SignatureScheme::RSA_PSS_SHA512,
            rustls::SignatureScheme::RSA_PKCS1_SHA256,
            rustls::SignatureScheme::RSA_PKCS1_SHA384,
            rustls::SignatureScheme::RSA_PKCS1_SHA512,
        ]
    }
}

/// Accepts any client certificate (identity is the fingerprint, checked
/// against pairing records after the handshake). Client auth is
/// mandatory: without requesting a certificate the client never sends
/// one and the server cannot identify the peer at all.
#[derive(Debug)]
struct AnyClientCert;

impl rustls::server::danger::ClientCertVerifier for AnyClientCert {
    fn verify_client_cert(
        &self, _end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::server::danger::ClientCertVerified, rustls::Error> {
        Ok(rustls::server::danger::ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self, _message: &[u8], _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }
    fn verify_tls13_signature(
        &self, _message: &[u8], _cert: &rustls::pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        vec![
            rustls::SignatureScheme::ECDSA_NISTP256_SHA256,
            rustls::SignatureScheme::ECDSA_NISTP384_SHA384,
            rustls::SignatureScheme::ED25519,
            rustls::SignatureScheme::RSA_PSS_SHA256,
            rustls::SignatureScheme::RSA_PSS_SHA384,
            rustls::SignatureScheme::RSA_PSS_SHA512,
            rustls::SignatureScheme::RSA_PKCS1_SHA256,
            rustls::SignatureScheme::RSA_PKCS1_SHA384,
            rustls::SignatureScheme::RSA_PKCS1_SHA512,
        ]
    }
    fn root_hint_subjects(&self) -> &[rustls::DistinguishedName] {
        &[]
    }
    fn client_auth_mandatory(&self) -> bool {
        true
    }
}

pub fn load_identity(data_dir: &Path) -> Identity {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let tls_dir = data_dir.join("tls");
    let (cert_der, key_der) = load_or_create_cert(&tls_dir);
    let fingerprint = hex(&Sha256::digest(&cert_der));
    // Pairing code derives from the private key material (a secret file
    // on this device only), so it is stable across restarts and changes
    // if the identity is ever regenerated.
    let mut h = Sha256::new();
    h.update(b"sutra-pairing-v1");
    h.update(&key_der);
    let digest = h.finalize();
    let n = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 900_000 + 100_000;
    let pairing_code = format!("{n:06}");

    let cert = rustls::pki_types::CertificateDer::from(cert_der);
    let key = rustls::pki_types::PrivateKeyDer::from(
        rustls::pki_types::PrivatePkcs8KeyDer::from(key_der));
    let server_config = rustls::ServerConfig::builder()
        .with_client_cert_verifier(Arc::new(AnyClientCert))
        .with_single_cert(vec![cert.clone()], key.clone_key())
        .expect("valid self-signed cert");
    let client_config = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptAnyCert))
        .with_client_auth_cert(vec![cert], key)
        .expect("valid self-signed cert");
    Identity {
        fingerprint,
        pairing_code,
        server_config: Arc::new(server_config),
        client_config: Arc::new(client_config),
    }
}

pub fn shared(data_dir: &Path) -> Arc<SyncShared> {
    Arc::new(SyncShared {
        identity: load_identity(data_dir),
        pair_failures: Mutex::new((0, std::time::Instant::now())),
        applied_counter: Mutex::new(0),
        session_busy: std::sync::atomic::AtomicBool::new(false),
    })
}

// ---- Wire helpers ---------------------------------------------------------

fn write_msg<W: Write>(w: &mut W, msg: &Value) -> Result<(), String> {
    let mut line = serde_json::to_string(msg).map_err(|e| e.to_string())?;
    line.push('\n');
    w.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    w.flush().map_err(|e| e.to_string())
}

/// Error string used when the peer closes the connection. rustls
/// reports a bare TCP close (no TLS close_notify) as an I/O error
/// rather than Ok(0); at the protocol level both mean the same thing
/// — the peer is gone — so they are normalised to this one value and
/// protocol steps that may legitimately end with a close check for it.
const PEER_CLOSED: &str = "peer closed the connection";

fn is_closed(e: &str) -> bool {
    e == PEER_CLOSED
}

fn read_msg<R: BufRead>(r: &mut R) -> Result<Value, String> {
    let mut line = String::new();
    let n = match r.read_line(&mut line) {
        Ok(n) => n,
        Err(e) => {
            if e.kind() == std::io::ErrorKind::UnexpectedEof
                || e.to_string().contains("close_notify")
            {
                return Err(PEER_CLOSED.into());
            }
            return Err(e.to_string());
        }
    };
    if n == 0 {
        return Err(PEER_CLOSED.into());
    }
    if line.len() > 64 * 1024 * 1024 {
        return Err("message too large".into());
    }
    serde_json::from_str(&line).map_err(|e| format!("bad message: {e}"))
}

fn held_map(db: &Db) -> Value {
    let cursors = db.held_cursors().unwrap_or_default();
    let mut map = serde_json::Map::new();
    for (k, v) in cursors {
        map.insert(k, json!(v));
    }
    Value::Object(map)
}

fn gather_ops(db: &Db, peer_held: &Value) -> Vec<OpRecord> {
    let mut out = Vec::new();
    let origins = db.held_cursors().unwrap_or_default();
    for origin in origins.keys() {
        let after = peer_held.get(origin).and_then(|v| v.as_i64()).unwrap_or(0);
        if let Ok(mut ops) = db.export_ops(origin, after) {
            out.append(&mut ops);
        }
    }
    out
}

fn hello_msg(db: &Db, shared: &SyncShared) -> Value {
    json!({
        "t": "hello",
        "device_id": db.device_id().unwrap_or_default(),
        "name": device_name(),
        "platform": std::env::consts::OS,
        "fingerprint": shared.identity.fingerprint,
        "held": held_map(db),
    })
}

fn is_paired(db: &Db, device_id: &str, fingerprint: &str) -> bool {
    db.list_peers().unwrap_or_default().iter().any(|p| {
        p.device_id == device_id && p.key_fingerprint == fingerprint && !p.revoked
    })
}

// ---- Client session -------------------------------------------------------

/// Connect to `address` ("host", "host:port", a Tailscale IP or a
/// MagicDNS name) and run one full bidirectional sync. `code` is the
/// pairing code shown on the OTHER device; needed only the first time.
pub fn sync_with_address(
    db: Arc<Db>, shared: Arc<SyncShared>, address: &str, code: Option<String>,
) -> Result<SyncOutcome, String> {
    let address = address.trim();
    let with_port = if address.contains(':') {
        address.to_string()
    } else {
        format!("{address}:{SYNC_PORT}")
    };
    let mut addrs = with_port.to_socket_addrs().map_err(|e| format!("address: {e}"))?;
    let addr = addrs.next().ok_or("address did not resolve")?;
    let tcp = TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(15))
        .map_err(|e| format!("connect: {e}"))?;
    let _ = tcp.set_read_timeout(Some(std::time::Duration::from_secs(60)));
    let _ = tcp.set_nodelay(true);

    let server_name = rustls::pki_types::ServerName::try_from("sutra.local")
        .map_err(|e| e.to_string())?;
    let conn = rustls::ClientConnection::new(shared.identity.client_config.clone(), server_name)
        .map_err(|e| format!("tls: {e}"))?;
    let mut stream = rustls::StreamOwned::new(conn, tcp);
    // Drive the handshake once so the peer certificate is available.
    stream.conn.complete_io(&mut stream.sock).map_err(|e| format!("tls: {e}"))?;
    let peer_fp = stream.conn.peer_certificates()
        .and_then(|certs| certs.first())
        .map(|c| hex(&Sha256::digest(c.as_ref())))
        .ok_or("peer presented no certificate")?;

    let mut reader = BufReader::new(stream);
    write_msg(reader.get_mut(), &hello_msg(&db, &shared))?;
    let peer_hello = read_msg(&mut reader).map_err(|e| {
        if is_closed(&e) {
            "the other device closed the connection before sync could start — \
             make sure LifeOS is open on it and the address is right".to_string()
        } else {
            e
        }
    })?;
    let peer_id = peer_hello.get("device_id").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let peer_name = peer_hello.get("name").and_then(|v| v.as_str()).unwrap_or("Device").to_string();
    let peer_platform = peer_hello.get("platform").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if peer_id.is_empty() {
        return Err("peer did not identify itself".into());
    }
    if peer_id == db.device_id().unwrap_or_default() {
        return Err("that address is this device itself".into());
    }

    if is_paired(&db, &peer_id, &peer_fp) {
        // Already trusted — proceed straight to sync.
    } else if let Some(c) = &code {
        write_msg(reader.get_mut(), &json!({ "t": "pair", "code": c }))?;
        let resp = read_msg(&mut reader)?;
        if resp.get("t").and_then(|v| v.as_str()) != Some("pair_ok") {
            return Err("pairing code was not accepted by the other device".into());
        }
        db.upsert_peer(&peer_id, &peer_name, &peer_platform, &peer_fp)
            .map_err(|e| e.to_string())?;
    } else {
        return Ok(SyncOutcome {
            status: "needs_pairing".into(), peer_device_id: peer_id,
            peer_name, sent: 0, received: 0, conflicts: 0,
        });
    }

    // Exchange: we ask first, then the peer asks us (same connection).
    write_msg(reader.get_mut(), &json!({ "t": "want", "held": held_map(&db) }))?;
    let mut ops_msg = read_msg(&mut reader)?;
    if ops_msg.get("t").and_then(|v| v.as_str()) == Some("need_pair") {
        // We trust the peer but it has no pairing record for us (its
        // data was reset, or an earlier attempt paired only one side).
        // Re-pair on this same connection instead of dying on a close.
        match &code {
            Some(c) => {
                write_msg(reader.get_mut(), &json!({ "t": "pair", "code": c }))?;
                let resp = read_msg(&mut reader)?;
                if resp.get("t").and_then(|v| v.as_str()) != Some("pair_ok") {
                    return Err("pairing code was not accepted by the other device".into());
                }
                db.upsert_peer(&peer_id, &peer_name, &peer_platform, &peer_fp)
                    .map_err(|e| e.to_string())?;
                write_msg(reader.get_mut(), &json!({ "t": "want", "held": held_map(&db) }))?;
                ops_msg = read_msg(&mut reader)?;
            }
            None => {
                return Ok(SyncOutcome {
                    status: "needs_pairing".into(), peer_device_id: peer_id,
                    peer_name, sent: 0, received: 0, conflicts: 0,
                });
            }
        }
    }
    let incoming: Vec<OpRecord> = serde_json::from_value(
        ops_msg.get("ops").cloned().unwrap_or(json!([]))).map_err(|e| e.to_string())?;
    let received = incoming.len();
    let report = db.apply_remote_ops(&incoming).map_err(|e| e.to_string())?;
    if received > 0 {
        shared.note_applied();
    }
    write_msg(reader.get_mut(), &json!({ "t": "applied", "held": held_map(&db) }))?;

    let peer_want = read_msg(&mut reader)?;
    let peer_held = peer_want.get("held").cloned().unwrap_or(json!({}));
    let outgoing = gather_ops(&db, &peer_held);
    let sent = outgoing.len();
    write_msg(reader.get_mut(), &json!({ "t": "ops", "ops": outgoing }))?;
    // The peer applies our ops before it replies, so if it closes
    // instead of sending the final "applied", the data still landed —
    // only the send cursors (a resend optimisation; applying is
    // idempotent) are skipped. That is a completed sync, not a failure.
    let applied_msg = match read_msg(&mut reader) {
        Ok(m) => Some(m),
        Err(e) if is_closed(&e) => None,
        Err(e) => return Err(e),
    };
    if let Some(held) = applied_msg.as_ref().and_then(|m| m.get("held")) {
        for (origin, seq) in held.as_object().cloned().unwrap_or_default() {
            let _ = db.set_send_cursor(&peer_id, &origin, seq.as_i64().unwrap_or(0));
        }
    }
    // Say bye before closing so the peer's final read completes
    // cleanly instead of surfacing as an abrupt-close error.
    let _ = write_msg(reader.get_mut(), &json!({ "t": "bye" }));
    // Remember how we reached this peer so automatic sync can
    // reconnect without the user typing the address again.
    let _ = db.set_peer_address(&peer_id, address);
    let _ = db.mark_peer_synced(&peer_id);
    Ok(SyncOutcome {
        status: "synced".into(), peer_device_id: peer_id, peer_name,
        sent, received, conflicts: report.conflicts,
    })
}

// ---- Server ---------------------------------------------------------------

fn handle_conn(tcp: TcpStream, db: Arc<Db>, shared: Arc<SyncShared>) {
    // The source IP of an incoming session is a Tailscale/LAN address
    // we can later initiate to — learned addresses make automatic
    // sync work in both directions after a single pairing.
    let src_ip = tcp.peer_addr().map(|a| a.ip().to_string()).unwrap_or_default();
    let _ = tcp.set_read_timeout(Some(std::time::Duration::from_secs(60)));
    let _ = tcp.set_nodelay(true);
    let conn = match rustls::ServerConnection::new(shared.identity.server_config.clone()) {
        Ok(c) => c,
        Err(_) => return,
    };
    let mut stream = rustls::StreamOwned::new(conn, tcp);
    if stream.conn.complete_io(&mut stream.sock).is_err() {
        return;
    }
    let peer_fp = stream.conn.peer_certificates()
        .and_then(|certs| certs.first())
        .map(|c| hex(&Sha256::digest(c.as_ref())));
    let mut reader = BufReader::new(stream);

    let hello = match read_msg(&mut reader) { Ok(m) => m, Err(_) => return };
    let peer_id = hello.get("device_id").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let peer_name = hello.get("name").and_then(|v| v.as_str()).unwrap_or("Device").to_string();
    let peer_platform = hello.get("platform").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if peer_id.is_empty() || peer_id == db.device_id().unwrap_or_default() {
        return;
    }
    if write_msg(reader.get_mut(), &hello_msg(&db, &shared)).is_err() {
        return;
    }

    let paired = peer_fp.as_deref()
        .map(|fp| is_paired(&db, &peer_id, fp))
        .unwrap_or(false);
    if !paired {
        let mut msg = match read_msg(&mut reader) { Ok(m) => m, Err(_) => return };
        if msg.get("t").and_then(|v| v.as_str()) == Some("want") {
            // The peer believes it is already paired with us, but we
            // hold no record of it. Ask it to pair on this connection
            // rather than closing and leaving it with an abrupt-close
            // error; it re-sends its "want" after pairing.
            if write_msg(reader.get_mut(), &json!({ "t": "need_pair" })).is_err() {
                return;
            }
            msg = match read_msg(&mut reader) { Ok(m) => m, Err(_) => return };
        }
        if msg.get("t").and_then(|v| v.as_str()) != Some("pair") {
            return;
        }
        if shared.pairing_locked() {
            let _ = write_msg(reader.get_mut(), &json!({ "t": "pair_denied", "reason": "locked" }));
            return;
        }
        let code = msg.get("code").and_then(|v| v.as_str()).unwrap_or_default();
        if code != shared.identity.pairing_code {
            shared.note_pair_failure();
            let _ = write_msg(reader.get_mut(), &json!({ "t": "pair_denied" }));
            return;
        }
        shared.reset_pair_failures();
        match &peer_fp {
            Some(fp) => {
                if db.upsert_peer(&peer_id, &peer_name, &peer_platform, fp).is_err() {
                    return;
                }
            }
            None => return,
        }
        if write_msg(reader.get_mut(), &json!({ "t": "pair_ok" })).is_err() {
            return;
        }
    }

    // Peer asks first.
    let want = match read_msg(&mut reader) { Ok(m) => m, Err(_) => return };
    let peer_held = want.get("held").cloned().unwrap_or(json!({}));
    let outgoing = gather_ops(&db, &peer_held);
    if write_msg(reader.get_mut(), &json!({ "t": "ops", "ops": outgoing })).is_err() {
        return;
    }
    let applied_msg = match read_msg(&mut reader) { Ok(m) => m, Err(_) => return };
    if let Some(held) = applied_msg.get("held") {
        for (origin, seq) in held.as_object().cloned().unwrap_or_default() {
            let _ = db.set_send_cursor(&peer_id, &origin, seq.as_i64().unwrap_or(0));
        }
    }
    // Then we ask.
    if write_msg(reader.get_mut(), &json!({ "t": "want", "held": held_map(&db) })).is_err() {
        return;
    }
    let ops_msg = match read_msg(&mut reader) { Ok(m) => m, Err(_) => return };
    let incoming: Vec<OpRecord> = serde_json::from_value(
        ops_msg.get("ops").cloned().unwrap_or(json!([]))).unwrap_or_default();
    let received = incoming.len();
    if db.apply_remote_ops(&incoming).is_ok() && received > 0 {
        shared.note_applied();
    }
    let _ = write_msg(reader.get_mut(), &json!({ "t": "applied", "held": held_map(&db) }));
    if !src_ip.is_empty() {
        let _ = db.set_peer_address(&peer_id, &src_ip);
    }
    let _ = db.mark_peer_synced(&peer_id);
    // Wait for the client's "bye" (or its close) so the session ends
    // by agreement. Older clients close without a bye; that close is
    // expected here and the read result is ignored either way.
    let _ = read_msg(&mut reader);
}

/// Listen for incoming sync sessions forever (one thread per session).
/// Bind failure is non-fatal: the app still works fully offline and can
/// initiate syncs itself.
pub fn run_server(db: Arc<Db>, shared: Arc<SyncShared>) {
    let listener = match TcpListener::bind(("0.0.0.0", SYNC_PORT)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("LifeOS sync: cannot bind port {SYNC_PORT}: {e}");
            return;
        }
    };
    for stream in listener.incoming() {
        match stream {
            Ok(tcp) => {
                let (db2, shared2) = (db.clone(), shared.clone());
                std::thread::spawn(move || handle_conn(tcp, db2, shared2));
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(200)),
        }
    }
}
