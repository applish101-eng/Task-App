//! Automatic background synchronisation.
//!
//! A single coordinator thread keeps this device in sync with every
//! paired peer that has a remembered address, using the same
//! peer-to-peer sessions as manual sync (see syncnet.rs). It syncs:
//!   * once at startup,
//!   * ~750 ms after the last local change (it watches the head of
//!     our own op log, so every mutation path is covered without
//!     touching call sites),
//!   * every 25 s as a fallback (also picks up peers that came back),
//!   * immediately when poked (the Sync window's "Sync now").
//! Failures back off exponentially (5s → 15s → 60s → 300s) and are
//! reported honestly through AutoStatus: "Synced" is only claimed
//! after a session completes and the peer's cursors cover our head.
//! The op log itself is the offline queue — nothing here ever drops
//! an unacknowledged operation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sutra_db::Db;

use crate::syncnet::{self, SyncShared};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AutoState {
    /// No paired peer with a known address yet, or everything acked.
    Idle,
    Syncing,
    /// The last round could not reach any peer; retry is scheduled.
    PeerDown,
}

pub struct AutoStatus {
    pub state: AutoState,
    /// Epoch ms of the last completed session with any peer.
    pub last_sync_ms: Option<i64>,
    pub last_error: Option<String>,
    /// Own ops not yet acknowledged by any paired peer.
    pub pending_total: i64,
    pub peers_total: usize,
}

pub struct AutoSync {
    pub enabled: AtomicBool,
    pub status: Mutex<AutoStatus>,
    poke: AtomicBool,
}

impl AutoSync {
    pub fn new(enabled: bool) -> Arc<AutoSync> {
        Arc::new(AutoSync {
            enabled: AtomicBool::new(enabled),
            status: Mutex::new(AutoStatus {
                state: AutoState::Idle,
                last_sync_ms: None,
                last_error: None,
                pending_total: 0,
                peers_total: 0,
            }),
            poke: AtomicBool::new(false),
        })
    }

    /// Ask the coordinator to run a round as soon as possible.
    pub fn poke(&self) {
        self.poke.store(true, Ordering::SeqCst);
    }

    fn set_status(&self, f: impl FnOnce(&mut AutoStatus)) {
        if let Ok(mut s) = self.status.lock() {
            f(&mut s);
        }
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn backoff(failures: u32) -> Duration {
    match failures {
        0 | 1 => Duration::from_secs(5),
        2 => Duration::from_secs(15),
        3 => Duration::from_secs(60),
        _ => Duration::from_secs(300),
    }
}

/// Ops of ours that no paired peer has acknowledged yet. With no
/// paired devices there is nothing to wait for — returns 0.
fn pending_total(db: &Db) -> i64 {
    let peers = db.list_peers().unwrap_or_default();
    if !peers.iter().any(|p| !p.revoked) {
        return 0;
    }
    let head = db.own_head_seq().unwrap_or(0);
    let me = db.device_id().unwrap_or_default();
    let mut acked = 0i64;
    for p in peers.iter().filter(|p| !p.revoked) {
        if let Ok(c) = db.send_cursor(&p.device_id, &me) {
            acked = acked.max(c);
        }
    }
    (head - acked).max(0)
}

pub fn run(db: Arc<Db>, shared: Arc<SyncShared>, auto: Arc<AutoSync>) {
    let mut last_head = db.own_head_seq().unwrap_or(0);
    let mut dirty_at: Option<Instant> = None;
    let mut startup = true;
    let mut failures: u32 = 0;
    let mut next_ok = Instant::now();
    let mut last_round = Instant::now() - Duration::from_secs(30);

    loop {
        std::thread::sleep(Duration::from_millis(400));
        let now = Instant::now();

        // Keep the status line fresh even between rounds.
        let peers = db.list_peers().unwrap_or_default();
        let known: Vec<_> = peers
            .iter()
            .filter(|p| !p.revoked && p.last_address.is_some())
            .collect();
        auto.set_status(|s| {
            s.pending_total = pending_total(&db);
            s.peers_total = known.len();
        });

        if !auto.enabled.load(Ordering::SeqCst) {
            startup = true; // sync promptly when re-enabled
            continue;
        }

        if let Ok(head) = db.own_head_seq() {
            if head != last_head {
                last_head = head;
                dirty_at = Some(now);
            }
        }

        let poked = auto.poke.swap(false, Ordering::SeqCst);
        let due = startup
            || poked
            || dirty_at.map(|t| now.duration_since(t) >= Duration::from_millis(750)).unwrap_or(false)
            || now.duration_since(last_round) >= Duration::from_secs(25);
        if !due || now < next_ok || syncnet::session_busy(&shared) {
            continue;
        }
        last_round = now;
        startup = false;
        if known.is_empty() {
            auto.set_status(|s| {
                s.state = AutoState::Idle;
                s.last_error = None;
            });
            continue;
        }

        auto.set_status(|s| s.state = AutoState::Syncing);
        let mut any_ok = false;
        let mut last_err: Option<String> = None;
        for peer in &known {
            let addr = peer.last_address.as_deref().unwrap_or_default();
            match syncnet::sync_with_address(db.clone(), shared.clone(), addr, None) {
                Ok(o) if o.status == "synced" => {
                    any_ok = true;
                }
                Ok(_) => {
                    last_err = Some(format!(
                        "{} needs the pairing code again — open Sync to re-pair",
                        peer.display_name
                    ));
                }
                Err(e) => {
                    last_err = Some(format!("{}: {e}", peer.display_name));
                }
            }
        }
        if any_ok {
            failures = 0;
            next_ok = now;
            dirty_at = None;
            auto.set_status(|s| {
                s.state = AutoState::Idle;
                s.last_sync_ms = Some(now_ms());
                s.last_error = None;
                s.pending_total = pending_total(&db);
            });
        } else {
            failures += 1;
            next_ok = now + backoff(failures);
            auto.set_status(|s| {
                s.state = AutoState::PeerDown;
                s.last_error = last_err;
            });
        }
    }
}
