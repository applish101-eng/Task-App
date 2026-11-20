//! Synchronization model: operation log + hybrid logical clock (HLC) +
//! per-entity causal metadata. Pure logic — no sockets, no I/O.
//!
//! Design rules (see docs/ARCHITECTURE.md §5):
//! - Every local mutation is written to SQLite in the SAME transaction as an
//!   append-only row in `sync_ops`. There is no state that exists without an op.
//! - Ops are idempotent: applying the same op twice is a no-op.
//! - Each entity carries `hlc` (last-writer metadata) and a `version` counter
//!   plus the set of device clocks it has seen (`causal` context is the op's
//!   `parents`). Timestamps NEVER decide a winner on their own: if two ops for
//!   the same entity are concurrent (neither causally precedes the other) and
//!   touch the same field/block, that is a CONFLICT — both payloads are kept
//!   and a conflict record is created for the user to resolve.
//! - Deletes are tombstones, never hard deletes, until all paired peers have
//!   acknowledged the tombstone and a retention window has passed.

/// Hybrid logical clock timestamp: (physical_ms, logical_counter, device_id).
/// Ordered lexicographically; used for display ordering and causal hints only.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hlc {
    pub physical_ms: i64,
    pub logical: u32,
    pub device_id: String,
}

impl Hlc {
    pub fn tick(&self, now_ms: i64, device_id: &str) -> Hlc {
        if now_ms > self.physical_ms {
            Hlc { physical_ms: now_ms, logical: 0, device_id: device_id.to_string() }
        } else {
            Hlc { physical_ms: self.physical_ms, logical: self.logical + 1, device_id: device_id.to_string() }
        }
    }

    /// Merge a remote HLC into the local one (standard HLC receive rule).
    pub fn merge(&self, remote: &Hlc, now_ms: i64, device_id: &str) -> Hlc {
        let max_phys = self.physical_ms.max(remote.physical_ms).max(now_ms);
        let logical = if max_phys == self.physical_ms && max_phys == remote.physical_ms {
            self.logical.max(remote.logical) + 1
        } else if max_phys == self.physical_ms {
            self.logical + 1
        } else if max_phys == remote.physical_ms {
            remote.logical + 1
        } else {
            0
        };
        Hlc { physical_ms: max_phys, logical, device_id: device_id.to_string() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    Create,
    Update,
    Delete, // tombstone
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncOp {
    pub op_id: String,        // UUIDv7 — globally unique, roughly time-ordered
    pub device_id: String,    // origin device
    pub device_seq: i64,      // per-device monotonic sequence (gapless per device)
    pub entity_type: String,  // "page" | "block" | "task" | ...
    pub entity_id: String,    // UUID of the entity
    pub kind: OpKind,
    /// Op IDs this op's author had already seen for this entity.
    /// Empty for a create. Used for causal ordering / concurrency detection.
    pub parents: Vec<String>,
    pub hlc: Hlc,
    /// Field-level payload (JSON object of changed fields) for Update,
    /// full row for Create, empty for Delete.
    pub payload_json: String,
}

/// Two ops on the same entity are concurrent when neither's history
/// contains the other. `history` = set of op IDs known to precede an op
/// (its parents, transitively — callers pass the already-expanded set).
pub fn is_concurrent(a_parents: &[String], a_id: &str, b_parents: &[String], b_id: &str) -> bool {
    !a_parents.iter().any(|p| p == b_id) && !b_parents.iter().any(|p| p == a_id) && a_id != b_id
}

/// Field-level merge decision for two concurrent updates.
/// Returns the list of fields that genuinely conflict (present in both
/// payloads with different values). Fields present in only one payload merge
/// cleanly. Callers keep BOTH values for conflicting fields in a conflict
/// record; nothing is overwritten silently.
pub fn conflicting_fields(a_fields: &[(&str, &str)], b_fields: &[(&str, &str)]) -> Vec<String> {
    let mut out = Vec::new();
    for (ka, va) in a_fields {
        for (kb, vb) in b_fields {
            if ka == kb && va != vb {
                out.push((*ka).to_string());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hlc_tick_and_merge_are_monotonic() {
        let h0 = Hlc { physical_ms: 100, logical: 0, device_id: "devA".into() };
        let h1 = h0.tick(50, "devA"); // clock went backwards -> logical bump
        assert!(h1 > h0);
        let h2 = h0.tick(200, "devA");
        assert_eq!(h2.physical_ms, 200);
        assert_eq!(h2.logical, 0);
        let remote = Hlc { physical_ms: 300, logical: 5, device_id: "devB".into() };
        let merged = h0.merge(&remote, 250, "devA");
        assert!(merged > remote);
    }

    #[test]
    fn concurrency_detection() {
        // B saw A -> not concurrent
        assert!(!is_concurrent(&["a1".into()], "b1", &[], "a1"));
        // Neither saw the other -> concurrent
        assert!(is_concurrent(&["x".into()], "a2", &["y".into()], "b2"));
    }

    #[test]
    fn field_conflicts_only_on_same_field_different_value() {
        let a = [("title", "Hello"), ("priority", "high")];
        let b = [("title", "Hello world"), ("due", "2026-11-21")];
        assert_eq!(conflicting_fields(&a, &b), vec!["title".to_string()]);
        let c = [("priority", "high")];
        assert!(conflicting_fields(&a, &c).is_empty());
    }
}
