//! Local-network sync transport (Phase 4).
//!
//! - Discovery: mDNS/DNS-SD (`_sutra._tcp`) via mdns-sd on desktop/Android.
//!   (iOS uses Bonjour natively — platform module still to come; manual
//!   address entry and the pairing flow work everywhere regardless.)
//! - Transport: TCP + TLS 1.3 (rustls, ring). Each device has a self-signed
//!   certificate generated on first run; its SHA-256 fingerprint IS the
//!   device identity. Trust is established by pairing (below), never by a CA.
//! - Pairing: the receiving device shows a 6-digit code on its Sync screen
//!   (derived from a secret stored next to its TLS key). The owner types
//!   that code on the connecting device. Both devices then store each
//!   other's fingerprint; later connections must present the same
//!   certificate or they are refused. 5 failed code attempts lock pairing
//!   for 60 seconds.
//! - The wire protocol exchanges op-log deltas in both directions over one
//!   connection; the sync ENGINE (apply/conflicts/cursors) lives in
//!   sutra-db and is transport-agnostic.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use sutra_db::{Db, OpRecord};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{TlsAcceptor, TlsConnector};

pub const SYNC_PORT: u16 = 47474;
const SERVICE_TYPE: &str = "_sutra._tcp.local.";

pub fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Sutra device".to_string())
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Discovered {
    pub device_id: String,
    pub name: String,
    pub addr: String,
}

pub struct NetState {
    pub identity: Identity,
    pub discovered: Mutex<Vec<Discovered>>,
    pub addrs: Mutex<HashMap<String, SocketAddr>>,
    pair_failures: Mutex<(u32, std::time::Instant)>,
}

impl NetState {
    pub fn note_addr(&self, device_id: &str, addr: SocketAddr) {
        if let Ok(mut m) = self.addrs.lock() {
            m.insert(device_id.to_string(), addr);
        }
    }
    pub fn addr_of(&self, device_id: &str) -> Option<SocketAddr> {
        self.addrs.lock().ok().and_then(|m| m.get(device_id).copied())
    }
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
    // moves. This verifier therefore accepts the certificate so the
    // handshake can complete; it does NOT grant trust by itself.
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

/// Accepts any client certificate (see load_identity for why): identity is
/// the fingerprint, checked against pairing records after the handshake.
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
    // Pairing code derives from the private key material (a secret file on
    // this device only), so it stays stable across restarts and changes if
    // the identity is ever regenerated.
    let mut h = Sha256::new();
    h.update(b"sutra-pairing-v1");
    h.update(&key_der);
    let digest = h.finalize();
    let n = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 900_000 + 100_000;
    let pairing_code = format!("{n:06}");

    let cert = rustls::pki_types::CertificateDer::from(cert_der);
    let key = rustls::pki_types::PrivateKeyDer::from(
        rustls::pki_types::PrivatePkcs8KeyDer::from(key_der));
    // The server REQUESTS a client certificate and accepts any presented
    // one: the certificate's fingerprint is the peer identity, verified
    // against the paired record at the application layer. Without
    // requesting it, the client never sends it and the server cannot
    // identify the peer at all.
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

// ---- Wire helpers ---------------------------------------------------------

async fn write_msg<W: AsyncWriteExt + Unpin>(w: &mut W, msg: &Value) -> Result<(), String> {
    let mut line = serde_json::to_string(msg).map_err(|e| e.to_string())?;
    line.push('\n');
    w.write_all(line.as_bytes()).await.map_err(|e| e.to_string())?;
    w.flush().await.map_err(|e| e.to_string())
}

async fn read_msg<R: AsyncBufReadExt + Unpin>(r: &mut R) -> Result<Value, String> {
    let mut line = String::new();
    // Op batches can be large; cap a single message at 64 MiB.
    let n = r.read_line(&mut line).await.map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("connection closed".into());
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

fn hello_msg(db: &Db, net: &NetState) -> Value {
    json!({
        "t": "hello",
        "device_id": db.device_id().unwrap_or_default(),
        "name": device_name(),
        "platform": std::env::consts::OS,
        "fingerprint": net.identity.fingerprint,
        "held": held_map(db),
    })
}

fn is_paired(db: &Db, device_id: &str, fingerprint: &str) -> bool {
    db.list_peers().unwrap_or_default().iter().any(|p| {
        p.device_id == device_id && p.key_fingerprint == fingerprint && !p.revoked
    })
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

// ---- Client session -------------------------------------------------------

pub async fn sync_with_address(
    db: Arc<Db>, net: Arc<NetState>, addr: SocketAddr, code: Option<String>,
) -> Result<SyncOutcome, String> {
    let connector = TlsConnector::from(net.identity.client_config.clone());
    let tcp = TcpStream::connect(addr).await.map_err(|e| format!("connect: {e}"))?;
    let server_name = rustls::pki_types::ServerName::try_from("sutra.local")
        .map_err(|e| e.to_string())?;
    let stream = connector.connect(server_name, tcp).await.map_err(|e| format!("tls: {e}"))?;
    let peer_fp = stream.get_ref().1.peer_certificates()
        .and_then(|certs| certs.first())
        .map(|c| hex(&Sha256::digest(c.as_ref())))
        .ok_or("peer presented no certificate")?;
    let (read_half, mut write_half) = tokio::io::split(stream);
    let mut reader = BufReader::new(read_half);

    write_msg(&mut write_half, &hello_msg(&db, &net)).await?;
    let peer_hello = read_msg(&mut reader).await?;
    let peer_id = peer_hello.get("device_id").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let peer_name = peer_hello.get("name").and_then(|v| v.as_str()).unwrap_or("Device").to_string();
    let peer_platform = peer_hello.get("platform").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if peer_id.is_empty() {
        return Err("peer did not identify itself".into());
    }
    if peer_id == db.device_id().unwrap_or_default() {
        return Err("that address is this device itself".into());
    }
    net.note_addr(&peer_id, addr);

    if is_paired(&db, &peer_id, &peer_fp) {
        // Already trusted — proceed straight to sync.
    } else if let Some(code) = code {
        write_msg(&mut write_half, &json!({ "t": "pair", "code": code })).await?;
        let resp = read_msg(&mut reader).await?;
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
    write_msg(&mut write_half, &json!({ "t": "want", "held": held_map(&db) })).await?;
    let ops_msg = read_msg(&mut reader).await?;
    let incoming: Vec<OpRecord> = serde_json::from_value(
        ops_msg.get("ops").cloned().unwrap_or(json!([]))).map_err(|e| e.to_string())?;
    let received = incoming.len();
    let report = db.apply_remote_ops(&incoming).map_err(|e| e.to_string())?;
    write_msg(&mut write_half, &json!({ "t": "applied", "held": held_map(&db) })).await?;

    let peer_want = read_msg(&mut reader).await?;
    let peer_held = peer_want.get("held").cloned().unwrap_or(json!({}));
    let outgoing = gather_ops(&db, &peer_held);
    let sent = outgoing.len();
    write_msg(&mut write_half, &json!({ "t": "ops", "ops": outgoing })).await?;
    let applied_msg = read_msg(&mut reader).await?;
    if let Some(held) = applied_msg.get("held") {
        for (origin, seq) in held.as_object().cloned().unwrap_or_default() {
            let _ = db.set_send_cursor(&peer_id, &origin, seq.as_i64().unwrap_or(0));
        }
    }
    let _ = db.mark_peer_synced(&peer_id);
    Ok(SyncOutcome {
        status: "synced".into(), peer_device_id: peer_id, peer_name,
        sent, received, conflicts: report.conflicts,
    })
}

// ---- Server ---------------------------------------------------------------

async fn handle_conn(stream: TcpStream, db: Arc<Db>, net: Arc<NetState>) {
    let acceptor = TlsAcceptor::from(net.identity.server_config.clone());
    let tls = match acceptor.accept(stream).await {
        Ok(s) => s,
        Err(_) => return,
    };
    let peer_fp = tls.get_ref().1.peer_certificates()
        .and_then(|certs| certs.first())
        .map(|c| hex(&Sha256::digest(c.as_ref())));
    let (read_half, mut write_half) = tokio::io::split(tls);
    let mut reader = BufReader::new(read_half);

    let hello = match read_msg(&mut reader).await { Ok(m) => m, Err(_) => return };
    let peer_id = hello.get("device_id").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let peer_name = hello.get("name").and_then(|v| v.as_str()).unwrap_or("Device").to_string();
    let peer_platform = hello.get("platform").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if peer_id.is_empty() {
        return;
    }
    if write_msg(&mut write_half, &hello_msg(&db, &net)).await.is_err() {
        return;
    }

    let paired = peer_fp.as_deref()
        .map(|fp| is_paired(&db, &peer_id, fp))
        .unwrap_or(false);
    if !paired {
        // Expect a pairing attempt.
        let msg = match read_msg(&mut reader).await { Ok(m) => m, Err(_) => return };
        if msg.get("t").and_then(|v| v.as_str()) != Some("pair") {
            return;
        }
        if net.pairing_locked() {
            let _ = write_msg(&mut write_half, &json!({ "t": "pair_denied", "reason": "locked" })).await;
            return;
        }
        let code = msg.get("code").and_then(|v| v.as_str()).unwrap_or_default();
        if code != net.identity.pairing_code {
            net.note_pair_failure();
            let _ = write_msg(&mut write_half, &json!({ "t": "pair_denied" })).await;
            return;
        }
        net.reset_pair_failures();
        match &peer_fp {
            Some(fp) => {
                if let Err(e) = db.upsert_peer(&peer_id, &peer_name, &peer_platform, fp) {
                    eprintln!("Sutra sync: could not record paired peer: {e}");
                }
            }
            None => eprintln!("Sutra sync: paired client presented no certificate"),
        }
        if write_msg(&mut write_half, &json!({ "t": "pair_ok" })).await.is_err() {
            return;
        }
    }

    // Peer asks first.
    let want = match read_msg(&mut reader).await { Ok(m) => m, Err(_) => return };
    let peer_held = want.get("held").cloned().unwrap_or(json!({}));
    let outgoing = gather_ops(&db, &peer_held);
    if write_msg(&mut write_half, &json!({ "t": "ops", "ops": outgoing })).await.is_err() {
        return;
    }
    let applied_msg = match read_msg(&mut reader).await { Ok(m) => m, Err(_) => return };
    if let Some(held) = applied_msg.get("held") {
        for (origin, seq) in held.as_object().cloned().unwrap_or_default() {
            let _ = db.set_send_cursor(&peer_id, &origin, seq.as_i64().unwrap_or(0));
        }
    }
    // Then we ask.
    if write_msg(&mut write_half, &json!({ "t": "want", "held": held_map(&db) })).await.is_err() {
        return;
    }
    let ops_msg = match read_msg(&mut reader).await { Ok(m) => m, Err(_) => return };
    let incoming: Vec<OpRecord> = serde_json::from_value(
        ops_msg.get("ops").cloned().unwrap_or(json!([]))).unwrap_or_default();
    let _ = db.apply_remote_ops(&incoming);
    let _ = write_msg(&mut write_half, &json!({ "t": "applied", "held": held_map(&db) })).await;
    let _ = db.mark_peer_synced(&peer_id);
}

pub async fn run_server(db: Arc<Db>, net: Arc<NetState>) {
    let listener = match TcpListener::bind(("0.0.0.0", SYNC_PORT)).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Sutra sync: cannot bind port {SYNC_PORT}: {e}");
            return;
        }
    };
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let (db2, net2) = (db.clone(), net.clone());
                tokio::spawn(async move { handle_conn(stream, db2, net2).await });
            }
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(200)).await,
        }
    }
}

// ---- Discovery (mDNS) -----------------------------------------------------

pub fn start_discovery(net: Arc<NetState>, own_device_id: String) {
    std::thread::spawn(move || {
        let daemon = match mdns_sd::ServiceDaemon::new() {
            Ok(d) => d,
            Err(_) => return,
        };
        // Advertise ourselves.
        let instance = format!("Sutra-{}", &own_device_id[..8.min(own_device_id.len())]);
        let host = format!("{}.local.", instance.to_lowercase());
        let name = device_name();
        let props = [
            ("device_id", own_device_id.as_str()),
            ("name", name.as_str()),
        ];
        if let Ok(info) = mdns_sd::ServiceInfo::new(
            SERVICE_TYPE, &instance, &host, "", SYNC_PORT, &props[..],
        ) {
            let _ = daemon.register(info.enable_addr_auto());
        }
        // Browse for peers.
        let receiver = match daemon.browse(SERVICE_TYPE) {
            Ok(r) => r,
            Err(_) => return,
        };
        while let Ok(event) = receiver.recv() {
            if let mdns_sd::ServiceEvent::ServiceResolved(info) = event {
                let peer_id = info.get_property_val_str("device_id")
                    .unwrap_or_default().to_string();
                if peer_id.is_empty() || peer_id == own_device_id {
                    continue;
                }
                let name = info.get_property_val_str("name")
                    .unwrap_or("Sutra device").to_string();
                if let Some(ip) = info.get_addresses().iter().next() {
                    let addr = SocketAddr::new(*ip, info.get_port());
                    net.note_addr(&peer_id, addr);
                    if let Ok(mut list) = net.discovered.lock() {
                        list.retain(|d| d.device_id != peer_id);
                        list.push(Discovered {
                            device_id: peer_id, name,
                            addr: addr.to_string(),
                        });
                    }
                }
            }
        }
    });
}

pub fn net_state(data_dir: &Path) -> Arc<NetState> {
    Arc::new(NetState {
        identity: load_identity(data_dir),
        discovered: Mutex::new(Vec::new()),
        addrs: Mutex::new(HashMap::new()),
        pair_failures: Mutex::new((0, std::time::Instant::now())),
    })
}

pub fn data_dir_hint() -> PathBuf {
    PathBuf::from(".")
}
