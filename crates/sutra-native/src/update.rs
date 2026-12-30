//! Part B: in-app updates from GitHub Releases.
//!
//! Safety rules (Combined Prompt Part B):
//! - Nothing downloads or installs until the user clicks Update.
//! - A check sends no vault data and the app holds no GitHub
//!   token; the repository is public, so plain HTTPS GETs do.
//! - Every release exe carries a SHA-256 checksum and a
//!   minisign (ed25519) signature. The public key is compiled
//!   in below; the private key never enters this repo — it
//!   lives only in the `RELEASE_SIGNING_KEY` Actions secret
//!   (see LifeOS-Update-Setup.md).
//! - Checksum or signature failure deletes the download and
//!   keeps the current version. Never downgrade.
//! - Installing flushes pending edits, backs the database up
//!   (VACUUM INTO, verified), swaps the exe keeping the
//!   previous one beside it, and rolls back if the new exe
//!   does not report healthy on first start. The vault and
//!   data folder are never touched; the database is never
//!   reset.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

/// Single source of truth for the app version: the Cargo
/// workspace version. The release workflow refuses to publish
/// a tag that does not match it.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Public repository, releases only read. No token in the app.
pub const RELEASES_LATEST_API: &str =
    "https://api.github.com/repos/applish101-eng/Task-App/releases/latest";

/// Release asset names (the release workflow publishes exactly
/// these three).
pub const EXE_ASSET: &str = "LifeOS-Windows.exe";
pub const CHECKSUM_ASSET: &str = "LifeOS-Windows.exe.sha256";
pub const SIGNATURE_ASSET: &str = "LifeOS-Windows.exe.minisig";

/// Baked-in minisign public key for release signatures.
/// The matching private key lives only on the owner's machine
/// and in the RELEASE_SIGNING_KEY Actions secret; it is never
/// committed. Downloads whose signature does not verify
/// against this key are deleted and never installed.
/// See LifeOS-Update-Setup.md.
pub const UPDATE_PUBKEY_B64: &str =
    "RWRcwO0Xi5N6Z/DkLuC2XdHEbDSbo1olMbvtUN5pOrKOCXjxcOTaBWgR";
pub const SIGNING_KEY_IS_PLACEHOLDER: bool = false;

/// Downloaded-and-verified exe waiting for Restart, beside the
/// running exe (same folder = same volume = atomic rename).
pub const READY_FILE_NAME: &str = "LifeOS-Windows.exe.new";
const DOWNLOAD_FILE_NAME: &str = "LifeOS-Windows.exe.download";

// ----------------------------------------------------------------
// Versions
// ----------------------------------------------------------------

/// A release version `vMAJOR.MINOR.PATCH` (a leading `v` and a
/// `-prerelease` suffix are accepted; a prerelease sorts below
/// the same release). Compared numerically, never as text, so
/// 0.10.0 > 0.9.0.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: bool,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim().strip_prefix('v').unwrap_or(text.trim());
        let (core, prerelease) = match text.split_once('-') {
            Some((core, _)) => (core, true),
            None => (text, false),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next().unwrap_or("0").parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Version {
            major,
            minor,
            patch,
            prerelease,
        })
    }

    pub fn current() -> Version {
        Version::parse(CURRENT_VERSION).unwrap_or(Version {
            major: 0,
            minor: 0,
            patch: 0,
            prerelease: false,
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch, !self.prerelease).cmp(&(
            other.major,
            other.minor,
            other.patch,
            !other.prerelease,
        ))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if self.prerelease {
            write!(f, "-pre")?;
        }
        Ok(())
    }
}

/// The one gate every update path goes through: only a
/// strictly newer version may be offered. Equal or older
/// (downgrade) is refused, always.
pub fn is_newer(candidate: Version, current: Version) -> bool {
    candidate > current
}

// ----------------------------------------------------------------
// Release metadata
// ----------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub version: Version,
    pub tag: String,
    /// Short release notes (first lines of the release body).
    pub notes: String,
    pub exe_url: String,
    pub exe_size: u64,
    pub checksum_url: String,
    pub signature_url: String,
}

/// Parse the GitHub "latest release" JSON. Returns `Ok(None)`
/// when the latest release is not newer than `current`
/// (including a downgrade — refused silently here, the caller
/// just shows "up to date"). A newer release missing any of
/// the three assets is an error, never a partial update.
pub fn parse_release_json(
    json: &str,
    current: Version,
) -> Result<Option<ReleaseInfo>, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("update check reply unreadable: {e}"))?;
    let tag = v["tag_name"]
        .as_str()
        .ok_or("update check reply has no version tag")?;
    let version =
        Version::parse(tag).ok_or_else(|| format!("release tag {tag} is not a version"))?;
    if !is_newer(version, current) {
        return Ok(None);
    }
    let asset = |name: &str| -> Option<(String, u64)> {
        v["assets"].as_array()?.iter().find_map(|a| {
            if a["name"].as_str() == Some(name) {
                Some((
                    a["browser_download_url"].as_str()?.to_string(),
                    a["size"].as_u64().unwrap_or(0),
                ))
            } else {
                None
            }
        })
    };
    let (exe_url, exe_size) = asset(EXE_ASSET)
        .ok_or_else(|| format!("release {tag} has no {EXE_ASSET} download"))?;
    let (checksum_url, _) = asset(CHECKSUM_ASSET)
        .ok_or_else(|| format!("release {tag} has no checksum file"))?;
    let (signature_url, _) = asset(SIGNATURE_ASSET)
        .ok_or_else(|| format!("release {tag} has no signature file"))?;
    let notes = v["body"]
        .as_str()
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(6)
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Some(ReleaseInfo {
        version,
        tag: tag.to_string(),
        notes,
        exe_url,
        exe_size,
        checksum_url,
        signature_url,
    }))
}

// ----------------------------------------------------------------
// HTTP (smallest client: ureq + the rustls/ring already in the
// app for sync; the platform certificate verifier — the
// Windows certificate store on Windows — for GitHub's
// certificate, so TLS interception Windows trusts does not
// fail the check; payloads still need the minisign
// signature and SHA-256 below before anything installs)
// ----------------------------------------------------------------

/// What the updater needs from the network. A trait so tests
/// run offline against fakes (no-internet, truncated download,
/// wrong signature) without touching GitHub.
pub trait Fetcher {
    fn get_text(&self, url: &str) -> Result<String, String>;
    /// Download `url` to `dest`, reporting (bytes so far,
    /// total if known). Returns bytes written.
    fn download(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<u64, String>;
}

pub struct UreqFetcher;

impl UreqFetcher {
    fn agent() -> ureq::Agent {
        // Reuse the ring provider the app already ships for
        // sync TLS instead of pulling a second crypto stack.
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(std::sync::Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .build();
        ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(15)))
            .timeout_recv_body(Some(Duration::from_secs(120)))
            .build()
            .new_agent()
    }

    fn get(&self, url: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
        Self::agent()
            .get(url)
            .header("User-Agent", &format!("LifeOS/{CURRENT_VERSION}"))
            .header("Accept", "application/vnd.github+json")
            .call()
            .map_err(|e| match e {
                // No release published yet (the state until
                // waa says "release" the first time).
                ureq::Error::StatusCode(404) => {
                    "no LifeOS release has been published yet".to_string()
                }
                ureq::Error::StatusCode(code) => {
                    format!("GitHub replied with an error ({code})")
                }
                other => format!("could not reach GitHub: {other}"),
            })
    }
}

impl Fetcher for UreqFetcher {
    fn get_text(&self, url: &str) -> Result<String, String> {
        let mut resp = self.get(url)?;
        resp.body_mut()
            .read_to_string()
            .map_err(|e| format!("could not read the reply: {e}"))
    }

    fn download(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<u64, String> {
        use std::io::Write;
        let mut resp = self.get(url)?;
        let total = resp.body().content_length();
        let mut reader = resp.body_mut().as_reader();
        let mut file = std::fs::File::create(dest)
            .map_err(|e| format!("could not create {}: {e}", dest.display()))?;
        let mut done: u64 = 0;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("download stopped partway: {e}"))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])
                .map_err(|e| format!("could not write the download: {e}"))?;
            done += n as u64;
            progress(done, total);
        }
        file.sync_all().ok();
        Ok(done)
    }
}

/// One update check. Offline or GitHub errors come back as
/// `Err` for the caller to keep quiet about (automatic checks)
/// or show plainly (manual checks). Sends nothing but the GET.
pub fn check_for_update(
    fetcher: &dyn Fetcher,
    current: Version,
) -> Result<Option<ReleaseInfo>, String> {
    let json = fetcher.get_text(RELEASES_LATEST_API)?;
    parse_release_json(&json, current)
}

// ----------------------------------------------------------------
// Download + verify
// ----------------------------------------------------------------

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file =
        std::fs::File::open(path).map_err(|e| format!("could not open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("could not read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Verify a downloaded exe against its checksum file text
/// (`<hex>  <name>` as sha256sum writes) and its minisign
/// signature text, under `pubkey_b64`. Any mismatch is an
/// error; the caller deletes the download.
pub fn verify_download(
    path: &Path,
    checksum_text: &str,
    signature_text: &str,
    pubkey_b64: &str,
) -> Result<(), String> {
    let expected = checksum_text
        .split_whitespace()
        .next()
        .ok_or("checksum file is empty")?
        .to_ascii_lowercase();
    let actual = sha256_file(path)?;
    if actual != expected {
        return Err(
            "checksum does not match — the download is damaged or was changed. \
             It has been deleted and your current version is untouched."
                .to_string(),
        );
    }
    let public_key = minisign_verify::PublicKey::from_base64(pubkey_b64)
        .map_err(|_| "the signing key built into this app is unreadable".to_string())?;
    let signature = minisign_verify::Signature::decode(signature_text)
        .map_err(|_| "the release signature file is unreadable".to_string())?;
    let mut verifier = public_key
        .verify_stream(&signature)
        .map_err(|_| "the release signature is not valid for this app".to_string())?;
    let mut file =
        std::fs::File::open(path).map_err(|e| format!("could not open {}: {e}", path.display()))?;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("could not read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        verifier.update(&buf[..n]);
    }
    verifier.finalize().map_err(|_| {
        "signature check failed — this download was not signed with the LifeOS \
         release key. It has been deleted and your current version is untouched."
            .to_string()
    })
}

/// Can we write in this folder? Probed before any download so
/// a read-only install folder fails with a clear message and
/// no partial state, not halfway through.
pub fn ensure_writable_dir(dir: &Path) -> Result<(), String> {
    let probe = dir.join(".lifeos-update-probe");
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            Ok(())
        }
        Err(e) => Err(format!(
            "LifeOS cannot write in its own folder ({}), so it cannot update itself there: {e}. \
             Move LifeOS to a folder you can write to, then try again. Nothing was changed.",
            dir.display()
        )),
    }
}

/// A verified download plus the checksum/signature texts it
/// was verified against, so a later start can re-verify the
/// leftover file before offering Restart again.
#[derive(Clone, Debug)]
pub struct VerifiedDownload {
    pub path: PathBuf,
    pub checksum_text: String,
    pub signature_text: String,
}

/// Download the release exe into `dir` (the running exe's
/// folder), verify size + checksum + signature, and leave it
/// as `READY_FILE_NAME` ready to swap in. On any failure the
/// partial download is deleted and the current version is
/// untouched.
pub fn download_and_verify(
    fetcher: &dyn Fetcher,
    release: &ReleaseInfo,
    dir: &Path,
    pubkey_b64: &str,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<VerifiedDownload, String> {
    ensure_writable_dir(dir)?;
    let download_path = dir.join(DOWNLOAD_FILE_NAME);
    let ready_path = dir.join(READY_FILE_NAME);
    let _ = std::fs::remove_file(&download_path);

    let attempt = (|| -> Result<(String, String), String> {
        let written = fetcher.download(&release.exe_url, &download_path, progress)?;
        if release.exe_size > 0 && written != release.exe_size {
            return Err(format!(
                "download stopped partway ({written} of {} bytes). \
                 It has been deleted and your current version is untouched.",
                release.exe_size
            ));
        }
        let checksum_text = fetcher.get_text(&release.checksum_url)?;
        let signature_text = fetcher.get_text(&release.signature_url)?;
        verify_download(&download_path, &checksum_text, &signature_text, pubkey_b64)?;
        Ok((checksum_text, signature_text))
    })();
    let (checksum_text, signature_text) = match attempt {
        Ok(texts) => texts,
        Err(e) => {
            let _ = std::fs::remove_file(&download_path);
            return Err(e);
        }
    };
    let _ = std::fs::remove_file(&ready_path);
    std::fs::rename(&download_path, &ready_path).map_err(|e| {
        let _ = std::fs::remove_file(&download_path);
        format!("could not put the verified download in place: {e}")
    })?;
    Ok(VerifiedDownload {
        path: ready_path,
        checksum_text,
        signature_text,
    })
}

// ----------------------------------------------------------------
// Install: backup, swap, health check, rollback
// ----------------------------------------------------------------

/// Verified database backup before installing, beside the
/// database in `backups/`. VACUUM INTO (never a raw copy of a
/// live WAL database), then opened and integrity-checked; a
/// backup that does not verify aborts the update.
pub fn backup_db_before_update(
    db: &sutra_db::Db,
    db_path: &Path,
    new_version: Version,
    unix_ms: i64,
) -> Result<PathBuf, String> {
    let dir = db_path
        .parent()
        .ok_or("database path has no folder")?
        .join("backups");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("could not create the backup folder: {e}"))?;
    let dest = dir.join(format!("sutra-pre-update-v{new_version}-{unix_ms}.db"));
    db.backup_to(&dest)
        .map_err(|e| format!("database backup before update failed: {e}"))?;
    let verified = sutra_db::Db::open(&dest)
        .and_then(|check| check.integrity_check())
        .unwrap_or(false);
    if !verified {
        return Err(
            "the pre-update database backup did not verify, so the update was stopped. \
             Nothing was changed."
                .to_string(),
        );
    }
    Ok(dest)
}

/// `LifeOS.exe` -> `LifeOS.previous.exe` beside it.
pub fn previous_path(exe: &Path) -> PathBuf {
    sibling_with_suffix(exe, "previous")
}

fn sibling_with_suffix(exe: &Path, suffix: &str) -> PathBuf {
    let stem = exe
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "LifeOS".to_string());
    let ext = exe
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    exe.with_file_name(format!("{stem}.{suffix}{ext}"))
}

/// Swap the verified new exe in: current -> `.previous`
/// (kept), new -> current name. On Windows a running exe can
/// be renamed but not overwritten, which is exactly this
/// order. Any failure puts the original name back, so the
/// folder is never left without a working LifeOS.
pub fn swap_in_new_exe(current_exe: &Path, new_file: &Path) -> Result<PathBuf, String> {
    if !new_file.exists() {
        return Err("the downloaded update is missing; nothing was changed".to_string());
    }
    let dir = current_exe.parent().ok_or("exe path has no folder")?;
    ensure_writable_dir(dir)?;
    let previous = previous_path(current_exe);
    if previous.exists() {
        std::fs::remove_file(&previous).map_err(|e| {
            format!(
                "could not remove the old previous version ({}): {e}. Nothing was changed.",
                previous.display()
            )
        })?;
    }
    std::fs::rename(current_exe, &previous)
        .map_err(|e| format!("could not set the current version aside: {e}"))?;
    if let Err(e) = std::fs::rename(new_file, current_exe) {
        // Put the working version back under its name.
        let _ = std::fs::rename(&previous, current_exe);
        return Err(format!(
            "could not put the new version in place: {e}. Your current version was restored."
        ));
    }
    Ok(previous)
}

/// Undo a swap after the new version failed its first start:
/// new -> `.failed` (removed), previous -> current name.
pub fn rollback_swap(current_exe: &Path, previous: &Path) -> Result<(), String> {
    if !previous.exists() {
        return Err("no previous version to roll back to".to_string());
    }
    let failed = sibling_with_suffix(current_exe, "failed");
    let _ = std::fs::remove_file(&failed);
    if current_exe.exists() {
        std::fs::rename(current_exe, &failed)
            .map_err(|e| format!("rollback could not set the new version aside: {e}"))?;
    }
    std::fs::rename(previous, current_exe).map_err(|e| {
        let _ = std::fs::rename(&failed, current_exe);
        format!("rollback could not restore the previous version: {e}")
    })?;
    let _ = std::fs::remove_file(&failed);
    Ok(())
}

/// First-start health marker, written before the new exe is
/// launched and cleared by the new exe once it has opened its
/// database. The old process supervises: healthy in time, or
/// roll back.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct HealthMarker {
    /// Version that must report healthy.
    pub version: String,
    /// Previous exe kept beside the new one.
    pub previous: String,
}

pub fn write_health_marker(path: &Path, marker: &HealthMarker) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("could not create the data folder: {e}"))?;
    }
    let json = serde_json::to_string(marker).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| format!("could not write the update marker: {e}"))
}

pub fn read_health_marker(path: &Path) -> Option<HealthMarker> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Called by a freshly started app: if a health marker names
/// this version, this start is the proof — clear it. Returns
/// true when a marker was cleared. A marker naming another
/// version is left for the supervisor / rollback path.
pub fn mark_healthy_if_matches(path: &Path, own_version: &str) -> bool {
    match read_health_marker(path) {
        Some(marker) if marker.version == own_version => {
            let _ = std::fs::remove_file(path);
            true
        }
        _ => false,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SuperviseOutcome {
    /// New version reported healthy; keep it.
    Healthy,
    /// New version exited or timed out before reporting
    /// healthy; the caller rolls back.
    Failed(String),
}

/// Launch the new exe and watch for its health marker to
/// clear. The child is killed if it hangs past `timeout`
/// without reporting healthy.
pub fn supervise_new_version(
    mut cmd: std::process::Command,
    marker_path: &Path,
    timeout: Duration,
) -> SuperviseOutcome {
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => return SuperviseOutcome::Failed(format!("new version would not start: {e}")),
    };
    let deadline = Instant::now() + timeout;
    loop {
        if !marker_path.exists() {
            return SuperviseOutcome::Healthy;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                return SuperviseOutcome::Failed(format!(
                    "new version exited during its first start ({status})"
                ));
            }
            Ok(None) => {}
            Err(e) => {
                return SuperviseOutcome::Failed(format!("could not watch the new version: {e}"));
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return SuperviseOutcome::Failed(
                "new version did not finish starting in time".to_string(),
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ----------------------------------------------------------------
// UI state (Settings > Updates + gear dot)
// ----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UpdatePhase {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Ready,
    Failed,
}

/// Messages from the update worker thread. The UI polls these
/// once a frame; nothing here ever blocks the window.
pub enum UpdateMsg {
    /// (result, was the check manual?) — automatic failures
    /// stay quiet, manual failures show their message.
    Checked(Result<Option<ReleaseInfo>, String>, bool),
    Progress(u64, Option<u64>),
    Downloaded(Result<VerifiedDownload, String>),
}

pub struct UpdateUi {
    pub phase: UpdatePhase,
    pub available: Option<ReleaseInfo>,
    pub progress: Option<(u64, Option<u64>)>,
    pub ready: Option<VerifiedDownload>,
    pub ready_version: Option<Version>,
    /// Plain-words status/error line for Settings > Updates.
    pub message: Option<String>,
    pub rx: Option<std::sync::mpsc::Receiver<UpdateMsg>>,
    /// "Later" was clicked: hide the ready prompt until the
    /// next start (Settings still offers Restart now).
    pub ready_dismissed: bool,
}

impl Default for UpdateUi {
    fn default() -> Self {
        UpdateUi {
            phase: UpdatePhase::Idle,
            available: None,
            progress: None,
            ready: None,
            ready_version: None,
            message: None,
            rx: None,
            ready_dismissed: false,
        }
    }
}

impl UpdateUi {
    /// Small dot on the Settings gear: a newer version is
    /// known (or already downloaded and waiting).
    pub fn dot(&self) -> bool {
        matches!(self.phase, UpdatePhase::Available | UpdatePhase::Ready)
    }

    pub fn busy(&self) -> bool {
        matches!(self.phase, UpdatePhase::Checking | UpdatePhase::Downloading)
    }
}

/// Leftover ready-update marker in the data folder, so
/// "Later" survives a restart: on the next start the file is
/// re-verified against these texts before Restart is offered.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ReadyMarker {
    pub version: String,
    pub checksum_text: String,
    pub signature_text: String,
}

// ----------------------------------------------------------------
// Tests (offline; Linux-simulated swap/rollback)
// ----------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    // minisign-verify's documented test vector: public key +
    // signature over the message "test". Test data only —
    // never the app's key.
    const TEST_PUBKEY: &str = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
    // Prehashed signature (modern minisign default, the form
    // the release workflow produces) over "test".
    const TEST_SIG: &str = "untrusted comment: signature from minisign secret key\n\
        RUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\n\
        trusted comment: timestamp:1556193335\tfile:test\n\
        y/rUw2y8/hOUYjZU71eHp/Wo1KZ40fGy2VJEDl34XMJM+TX48Ss/17u3IvIfbVR1FkZZSNCisQbuQY+bHwhEBg==";

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lifeos-update-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[derive(Default)]
    struct FakeFetcher {
        texts: HashMap<String, String>,
        files: HashMap<String, Vec<u8>>,
        offline: bool,
    }

    impl Fetcher for FakeFetcher {
        fn get_text(&self, url: &str) -> Result<String, String> {
            if self.offline {
                return Err("could not reach GitHub: offline".to_string());
            }
            self.texts
                .get(url)
                .cloned()
                .ok_or_else(|| format!("404 {url}"))
        }
        fn download(
            &self,
            url: &str,
            dest: &Path,
            progress: &mut dyn FnMut(u64, Option<u64>),
        ) -> Result<u64, String> {
            if self.offline {
                return Err("could not reach GitHub: offline".to_string());
            }
            let bytes = self.files.get(url).ok_or_else(|| format!("404 {url}"))?;
            std::fs::write(dest, bytes).unwrap();
            progress(bytes.len() as u64, Some(bytes.len() as u64));
            Ok(bytes.len() as u64)
        }
    }

    fn release_json(tag: &str, size: u64) -> String {
        format!(
            r#"{{"tag_name":"{tag}","body":"Notes line one\n\n- a fix","assets":[
              {{"name":"{EXE_ASSET}","browser_download_url":"https://example.test/exe","size":{size}}},
              {{"name":"{CHECKSUM_ASSET}","browser_download_url":"https://example.test/sha","size":90}},
              {{"name":"{SIGNATURE_ASSET}","browser_download_url":"https://example.test/sig","size":200}}
            ]}}"#
        )
    }

    fn fake_release(fetcher: &mut FakeFetcher, exe_bytes: &[u8]) -> ReleaseInfo {
        fetcher
            .files
            .insert("https://example.test/exe".into(), exe_bytes.to_vec());
        fetcher.texts.insert(
            "https://example.test/sha".into(),
            format!("{}  {EXE_ASSET}\n", sha256_hex(exe_bytes)),
        );
        fetcher
            .texts
            .insert("https://example.test/sig".into(), TEST_SIG.to_string());
        parse_release_json(&release_json("v9.9.9", exe_bytes.len() as u64), Version::current())
            .unwrap()
            .unwrap()
    }

    #[test]
    fn version_compare_and_downgrade_refused() {
        assert!(is_newer(
            Version::parse("v0.2.0").unwrap(),
            Version::parse("0.1.0").unwrap()
        ));
        assert!(is_newer(
            Version::parse("0.10.0").unwrap(),
            Version::parse("0.9.0").unwrap()
        ));
        // Equal and older are never offered.
        assert!(!is_newer(
            Version::parse("0.1.0").unwrap(),
            Version::parse("v0.1.0").unwrap()
        ));
        assert!(!is_newer(
            Version::parse("0.1.0").unwrap(),
            Version::parse("0.2.0").unwrap()
        ));
        // A prerelease sorts below its release.
        assert!(is_newer(
            Version::parse("0.2.0").unwrap(),
            Version::parse("0.2.0-beta").unwrap()
        ));
        assert!(Version::parse("not-a-version").is_none());
        // Release JSON: downgrade and same-version yield None.
        let current = Version::parse("1.0.0").unwrap();
        assert!(parse_release_json(&release_json("v0.9.0", 4), current)
            .unwrap()
            .is_none());
        assert!(parse_release_json(&release_json("v1.0.0", 4), current)
            .unwrap()
            .is_none());
        let newer = parse_release_json(&release_json("v1.0.1", 4), current)
            .unwrap()
            .unwrap();
        assert_eq!(newer.notes, "Notes line one\n- a fix");
        // A newer release missing assets is an error, not a
        // partial update.
        assert!(parse_release_json(
            r#"{"tag_name":"v2.0.0","body":"","assets":[]}"#,
            current
        )
        .is_err());
    }

    #[test]
    fn no_internet_check_is_a_quiet_error() {
        let fetcher = FakeFetcher {
            offline: true,
            ..Default::default()
        };
        // Err, not a panic and not a fake "update": the caller
        // keeps automatic checks silent on this.
        assert!(check_for_update(&fetcher, Version::current()).is_err());
    }

    #[test]
    fn good_download_verifies_and_lands_ready() {
        let dir = temp_dir("good");
        let mut fetcher = FakeFetcher::default();
        // The test signature signs the message "test".
        let release = fake_release(&mut fetcher, b"test");
        let ready =
            download_and_verify(&fetcher, &release, &dir, TEST_PUBKEY, &mut |_, _| {}).unwrap();
        assert_eq!(ready.path, dir.join(READY_FILE_NAME));
        assert_eq!(std::fs::read(&ready.path).unwrap(), b"test");
        assert!(!dir.join(DOWNLOAD_FILE_NAME).exists());
    }

    #[test]
    fn wrong_signature_rejected_and_deleted() {
        let dir = temp_dir("badsig");
        let mut fetcher = FakeFetcher::default();
        // Checksum matches these bytes; the signature signs
        // "test", not "Test" — verification must fail.
        let release = fake_release(&mut fetcher, b"Test");
        let err = download_and_verify(&fetcher, &release, &dir, TEST_PUBKEY, &mut |_, _| {})
            .unwrap_err();
        assert!(err.contains("signature"), "{err}");
        assert!(!dir.join(DOWNLOAD_FILE_NAME).exists());
        assert!(!dir.join(READY_FILE_NAME).exists());
    }

    #[test]
    fn placeholder_key_can_never_verify() {
        // Fail-closed until waa's real key replaces the
        // placeholder: even a correctly signed download is
        // refused and deleted.
        let dir = temp_dir("placeholder");
        let mut fetcher = FakeFetcher::default();
        let release = fake_release(&mut fetcher, b"test");
        assert!(!SIGNING_KEY_IS_PLACEHOLDER);
        assert!(
            download_and_verify(&fetcher, &release, &dir, UPDATE_PUBKEY_B64, &mut |_, _| {})
                .is_err()
        );
        assert!(!dir.join(READY_FILE_NAME).exists());
    }

    #[test]
    fn checksum_mismatch_rejected_and_deleted() {
        let dir = temp_dir("badsha");
        let mut fetcher = FakeFetcher::default();
        let release = fake_release(&mut fetcher, b"test");
        fetcher.texts.insert(
            "https://example.test/sha".into(),
            format!("{}  {EXE_ASSET}\n", sha256_hex(b"other bytes")),
        );
        let err = download_and_verify(&fetcher, &release, &dir, TEST_PUBKEY, &mut |_, _| {})
            .unwrap_err();
        assert!(err.contains("checksum"), "{err}");
        assert!(!dir.join(DOWNLOAD_FILE_NAME).exists());
        assert!(!dir.join(READY_FILE_NAME).exists());
    }

    #[test]
    fn truncated_download_rejected_and_deleted() {
        let dir = temp_dir("truncated");
        let mut fetcher = FakeFetcher::default();
        let mut release = fake_release(&mut fetcher, b"test");
        release.exe_size = 10_000; // GitHub said bigger than arrived
        let err = download_and_verify(&fetcher, &release, &dir, TEST_PUBKEY, &mut |_, _| {})
            .unwrap_err();
        assert!(err.contains("partway"), "{err}");
        assert!(!dir.join(DOWNLOAD_FILE_NAME).exists());
        assert!(!dir.join(READY_FILE_NAME).exists());
    }

    #[test]
    fn read_only_folder_errors_before_any_download() {
        let dir = temp_dir("readonly");
        let mut perms = std::fs::metadata(&dir).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&dir, perms).unwrap();
        // Running as root ignores permission bits; only assert
        // when the probe can actually fail.
        let probe = dir.join(".probe");
        if std::fs::write(&probe, b"").is_err() {
            let mut fetcher = FakeFetcher::default();
            let release = fake_release(&mut fetcher, b"test");
            let err =
                download_and_verify(&fetcher, &release, &dir, TEST_PUBKEY, &mut |_, _| {})
                    .unwrap_err();
            assert!(err.contains("cannot write"), "{err}");
            assert!(!dir.join(DOWNLOAD_FILE_NAME).exists());
        } else {
            let _ = std::fs::remove_file(&probe);
        }
        let mut perms = std::fs::metadata(&dir).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        std::fs::set_permissions(&dir, perms).unwrap();
        // Same failure, root-proof: the "folder" is a file, so
        // the writability probe cannot create anything in it.
        let not_a_dir = dir.join("not-a-folder");
        std::fs::write(&not_a_dir, b"x").unwrap();
        let mut fetcher = FakeFetcher::default();
        let release = fake_release(&mut fetcher, b"test");
        let err = download_and_verify(&fetcher, &release, &not_a_dir, TEST_PUBKEY, &mut |_, _| {})
            .unwrap_err();
        assert!(err.contains("cannot write"), "{err}");
        assert!(err.contains("Nothing was changed"), "{err}");
    }

    #[test]
    fn swap_keeps_previous_and_rollback_restores() {
        let dir = temp_dir("swap");
        let exe = dir.join("LifeOS.exe");
        let new = dir.join(READY_FILE_NAME);
        std::fs::write(&exe, b"old version").unwrap();
        std::fs::write(&new, b"new version").unwrap();
        let previous = swap_in_new_exe(&exe, &new).unwrap();
        assert_eq!(previous, dir.join("LifeOS.previous.exe"));
        assert_eq!(std::fs::read(&exe).unwrap(), b"new version");
        assert_eq!(std::fs::read(&previous).unwrap(), b"old version");
        assert!(!new.exists());
        // New version fails first start: roll back.
        rollback_swap(&exe, &previous).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"old version");
        assert!(!previous.exists());
        assert!(!dir.join("LifeOS.failed.exe").exists());
        // Missing download: nothing changes.
        assert!(swap_in_new_exe(&exe, &new).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"old version");
    }

    #[test]
    fn health_marker_round_trip() {
        let dir = temp_dir("health");
        let marker_path = dir.join("update-health.json");
        write_health_marker(
            &marker_path,
            &HealthMarker {
                version: "0.2.0".into(),
                previous: "LifeOS.previous.exe".into(),
            },
        )
        .unwrap();
        // Another version starting does not clear it.
        assert!(!mark_healthy_if_matches(&marker_path, "0.1.0"));
        assert!(marker_path.exists());
        // The new version itself clears it.
        assert!(mark_healthy_if_matches(&marker_path, "0.2.0"));
        assert!(!marker_path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn supervise_healthy_and_failed_starts() {
        let dir = temp_dir("supervise");
        let marker_path = dir.join("update-health.json");
        // Healthy: child clears the marker, supervisor keeps it.
        write_health_marker(
            &marker_path,
            &HealthMarker {
                version: "0.2.0".into(),
                previous: "p".into(),
            },
        )
        .unwrap();
        let mut cmd = std::process::Command::new("sh");
        cmd.arg("-c").arg(format!("rm -f '{}'; sleep 0.2", marker_path.display()));
        assert_eq!(
            supervise_new_version(cmd, &marker_path, Duration::from_secs(5)),
            SuperviseOutcome::Healthy
        );
        // Failed: child exits without clearing the marker.
        write_health_marker(
            &marker_path,
            &HealthMarker {
                version: "0.2.0".into(),
                previous: "p".into(),
            },
        )
        .unwrap();
        let mut cmd = std::process::Command::new("sh");
        cmd.arg("-c").arg("exit 3");
        assert!(matches!(
            supervise_new_version(cmd, &marker_path, Duration::from_secs(5)),
            SuperviseOutcome::Failed(_)
        ));
        // Hung: child never reports; supervisor kills it.
        let mut cmd = std::process::Command::new("sh");
        cmd.arg("-c").arg("sleep 30");
        assert!(matches!(
            supervise_new_version(cmd, &marker_path, Duration::from_millis(300)),
            SuperviseOutcome::Failed(_)
        ));
    }

    /// Live network check against the real public repo.
    /// Ignored by default; run explicitly:
    /// cargo test -p sutra-native live_github -- --ignored
    /// Until the first release exists GitHub answers 404,
    /// which must come back as the plain "no release yet"
    /// error, not a crash or a fake update.
    #[test]
    #[ignore]
    fn live_github_check() {
        match check_for_update(&UreqFetcher, Version::current()) {
            Ok(found) => println!("live check: {found:?}"),
            Err(e) => println!("live check error: {e}"),
        }
    }

    #[test]
    fn backup_created_and_verified_before_update() {
        let dir = temp_dir("backup");
        let db_path = dir.join("sutra.db");
        let db = sutra_db::Db::open(&db_path).unwrap();
        db.set_setting("ui.layout", "{}").unwrap();
        let backup =
            backup_db_before_update(&db, &db_path, Version::parse("0.2.0").unwrap(), 12345)
                .unwrap();
        assert_eq!(
            backup,
            dir.join("backups").join("sutra-pre-update-v0.2.0-12345.db")
        );
        let check = sutra_db::Db::open(&backup).unwrap();
        assert!(check.integrity_check().unwrap());
        assert_eq!(check.get_setting("ui.layout").unwrap().as_deref(), Some("{}"));
        // The live database is untouched.
        assert!(db_path.exists());
    }
}
