//! The Sync window: this device's pairing code, connect-to-a-device
//! form, paired devices, and conflict resolution. All state lives in
//! app.rs; transport lives in syncnet.rs. Status text only ever
//! reflects completed operations — a sync in flight says "Syncing…".

use eframe::egui::{self, RichText};
use sutra_db::now_ms;

use crate::app::SutraApp;
use crate::components;
use crate::icons::Icon;
use crate::tokens;

fn ago(ts_ms: i64) -> String {
    let secs = (now_ms() - ts_ms).max(0) / 1000;
    if secs < 60 {
        "just now".to_string()
    } else if secs < 3600 {
        format!("{} min ago", secs / 60)
    } else if secs < 86_400 {
        format!("{} h ago", secs / 3600)
    } else {
        format!("{} d ago", secs / 86_400)
    }
}

/// One-line summary of one side of a conflict payload.
fn side_summary(payload_json: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(payload_json).unwrap_or(serde_json::json!({}));
    if let Some(state) = v.get("state").and_then(|s| s.as_str()) {
        return if state == "deleted" { "Deleted".to_string() } else { "Kept (edited)".to_string() };
    }
    if let Some(field) = v.get("field").and_then(|s| s.as_str()) {
        if field == "placement" {
            return "Moved to another place in the Kanban".to_string();
        }
        return match v.get(field) {
            Some(serde_json::Value::Null) => "(cleared)".to_string(),
            Some(serde_json::Value::String(s)) if s.chars().count() > 42 => {
                format!("{}…", s.chars().take(42).collect::<String>())
            }
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => String::new(),
        };
    }
    String::new()
}

fn entity_label(entity_type: &str, field: Option<&str>) -> String {
    let what = match entity_type {
        "page" => "Page",
        "task" => "To-do",
        "event" => "Event",
        "board_column" => "Kanban column",
        "board_card" => "Kanban card",
        _ => "Item",
    };
    match field {
        Some("title") => format!("{what} · title"),
        Some("blocks") => format!("{what} · content"),
        Some("description") => format!("{what} · notes"),
        Some("status") => format!("{what} · status"),
        Some("priority") => format!("{what} · priority"),
        Some("start_date") => format!("{what} · start date"),
        Some("due_date") => format!("{what} · due date"),
        Some("name") => format!("{what} · name"),
        Some("sort_key") => format!("{what} · order"),
        Some("placement") => format!("{what} · position"),
        Some(_) => what.to_string(),
        None => format!("{what} · edited vs deleted"),
    }
}

impl SutraApp {
    pub fn sync_window(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
        let mut open = self.sync_open;
        let mut do_sync = false;
        let mut toggle_auto: Option<bool> = None;
        let mut revoke: Option<String> = None;
        let mut resolve: Option<(String, bool)> = None;

        let code = self
            .sync_shared
            .as_ref()
            .map(|s| s.identity.pairing_code.clone())
            .unwrap_or_default();

        let (fade, rise) = crate::motion::popup_t(ctx, egui::Id::new("sync_window"));
        crate::popup::scrim(ctx, "sync_scrim", (115.0 * fade) as u8);
        egui::Window::new("")
            .id(egui::Id::new("sync_window"))
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, rise))
            .fixed_size(egui::vec2(520.0, 560.0))
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S5), |ui, pal| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Sync").size(tokens::TYPE_TITLE.size).strong().color(pal.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if components::icon_button(ui, &pal, Icon::X, "Close").clicked() {
                            open = false;
                        }
                    });
                });
                ui.label(
                    RichText::new("Your data syncs directly between your own devices — encrypted, no LifeOS server in between.")
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.secondary),
                );
                ui.add_space(tokens::S3);

                egui::ScrollArea::vertical().show(ui, |ui| {
                    components::section_label(ui, &pal, "Automatic sync");
                    if components::checkbox(
                        ui,
                        &pal,
                        self.sync_auto_enabled,
                        "Sync automatically in the background",
                    ) {
                        toggle_auto = Some(!self.sync_auto_enabled);
                    }
                    let auto_line = if !self.sync_auto_enabled {
                        "Off — use Sync now below to sync manually.".to_string()
                    } else if !self.sync_peers.iter().any(|p| !p.revoked) {
                        "Pair a device below and it will stay in sync on its own.".to_string()
                    } else {
                        match self.sync_auto_state {
                            crate::autosync::AutoState::Syncing => "Syncing…".to_string(),
                            crate::autosync::AutoState::PeerDown => match &self.sync_auto_error {
                                Some(e) => format!("A device is unreachable — changes are saved on this device and will sync when it's back. ({e})"),
                                None => "A device is unreachable — changes are saved on this device and will sync when it's back.".to_string(),
                            },
                            crate::autosync::AutoState::Idle => {
                                if self.sync_auto_pending > 0 {
                                    format!("{} change{} waiting to sync", self.sync_auto_pending, if self.sync_auto_pending == 1 { "" } else { "s" })
                                } else {
                                    match self.sync_auto_last_ms {
                                        Some(ts) => format!("Everything is synced · last sync {}", ago(ts)),
                                        None => "Everything is synced".to_string(),
                                    }
                                }
                            }
                        }
                    };
                    ui.label(RichText::new(auto_line).size(tokens::TYPE_CAPTION.size).color(pal.secondary));
                    ui.add_space(tokens::S3);

                    components::section_label(ui, &pal, "This device");
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Pairing code").size(tokens::TYPE_UI.size).color(pal.text));
                        ui.label(
                            RichText::new(&code)
                                .size(tokens::TYPE_H3.size)
                                .strong()
                                .monospace()
                                .color(pal.accent),
                        );
                    });
                    ui.label(
                        RichText::new("On your other device, type this device's address, then enter this code when asked. The code never changes unless this device's identity is reset.")
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.secondary),
                    );
                    ui.add_space(tokens::S3);

                    components::section_label(ui, &pal, "Sync with a device");
                    ui.label(RichText::new("Address (LAN IP, Tailscale IP or name)").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
                    components::text_input(
                        ui,
                        &pal,
                        &mut self.sync_addr,
                        "e.g. 192.168.1.8 or 100.64.0.2",
                        f32::INFINITY,
                    );
                    ui.add_space(tokens::S1);
                    ui.label(RichText::new("Pairing code (first time only)").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
                    components::text_input(
                        ui,
                        &pal,
                        &mut self.sync_code,
                        "6-digit code shown on the other device",
                        f32::INFINITY,
                    );
                    ui.add_space(tokens::S2);
                    ui.horizontal(|ui| {
                        let btn = components::primary_button(ui, &pal, if self.sync_running { "Syncing…" } else { "Sync now" });
                        if btn.clicked() && !self.sync_running {
                            do_sync = true;
                        }
                        if self.sync_running {
                            ui.spinner();
                        }
                    });
                    if !self.sync_status.is_empty() {
                        ui.add_space(tokens::S1);
                        ui.label(RichText::new(&self.sync_status).size(tokens::TYPE_CAPTION.size).color(pal.secondary));
                    }
                    ui.add_space(tokens::S3);

                    components::section_label(ui, &pal, "Paired devices");
                    if self.sync_peers.is_empty() {
                        ui.label(
                            RichText::new("No devices paired yet.")
                                .size(tokens::TYPE_CAPTION.size)
                                .color(pal.secondary),
                        );
                    }
                    for peer in &self.sync_peers {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(format!("{}{}", peer.display_name, if peer.revoked { " (revoked)" } else { "" }))
                                        .size(tokens::TYPE_UI.size)
                                        .color(pal.text),
                                );
                                ui.label(
                                    RichText::new(match peer.last_sync_at {
                                        Some(ts) => format!("{} · last synced {}", peer.platform, ago(ts)),
                                        None => format!("{} · not synced yet", peer.platform),
                                    })
                                    .size(tokens::TYPE_CAPTION.size)
                                    .color(pal.secondary),
                                );
                            });
                            if !peer.revoked {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if components::secondary_button(ui, &pal, "Revoke").clicked() {
                                        revoke = Some(peer.device_id.clone());
                                    }
                                });
                            }
                        });
                        ui.add_space(tokens::S1);
                    }

                    if !self.sync_conflicts.is_empty() {
                        ui.add_space(tokens::S3);
                        components::section_label(ui, &pal, "Conflicts to resolve");
                        ui.label(
                            RichText::new("Both devices changed the same thing while apart. Nothing was overwritten — pick which version to keep.")
                                .size(tokens::TYPE_CAPTION.size)
                                .color(pal.secondary),
                        );
                        for c in &self.sync_conflicts {
                            ui.add_space(tokens::S2);
                            ui.label(
                                RichText::new(entity_label(&c.entity_type, c.field.as_deref()))
                                    .size(tokens::TYPE_UI.size)
                                    .strong()
                                    .color(pal.text),
                            );
                            ui.label(RichText::new(format!("Mine: {}", side_summary(&c.local_payload_json))).size(tokens::TYPE_CAPTION.size).color(pal.secondary));
                            ui.label(RichText::new(format!("Theirs: {}", side_summary(&c.remote_payload_json))).size(tokens::TYPE_CAPTION.size).color(pal.secondary));
                            ui.horizontal(|ui| {
                                if components::secondary_button(ui, &pal, "Keep mine").clicked() {
                                    resolve = Some((c.id.clone(), false));
                                }
                                if components::secondary_button(ui, &pal, "Keep theirs").clicked() {
                                    resolve = Some((c.id.clone(), true));
                                }
                            });
                        }
                    }
                });
                });
            });

        self.sync_open = open;
        if let Some(on) = toggle_auto {
            self.set_auto_sync(on);
        }
        if do_sync {
            self.start_sync();
        }
        if let Some(device_id) = revoke {
            if let Some(db) = &self.db {
                let _ = db.revoke_peer(&device_id);
            }
            self.refresh_sync_lists();
        }
        if let Some((conflict_id, keep_remote)) = resolve {
            if let Some(db) = &self.db {
                if db.resolve_conflict(&conflict_id, keep_remote).is_ok() {
                    self.reload_pages();
                    self.reload_tasks();
                    self.reload_events();
                    self.reload_board();
                }
            }
            self.refresh_sync_lists();
        }
    }
}
