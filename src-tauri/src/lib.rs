//! Tauri 2 shell: owns the SQLite database, exposes typed commands to the
//! frontend, and (from Phase 4) runs the local sync server.
//! Business rules live in `sutra-core` / `sutra-db`, never in React.

use serde::Serialize;
use std::sync::Mutex;
use sutra_core::calendar::{self, AdDate, BsDate};
use tauri::Manager;

pub struct AppState {
    pub db: Mutex<Option<sutra_db::Db>>,
    pub device_id: Mutex<Option<String>>,
}

#[derive(Serialize)]
pub struct AppInfo {
    pub version: String,
    pub device_id: Option<String>,
    pub schema_version: i64,
    pub storage: String,
}

#[tauri::command]
fn app_info(state: tauri::State<'_, AppState>) -> Result<AppInfo, String> {
    let guard = state.db.lock().map_err(|_| "db lock poisoned".to_string())?;
    let db = guard.as_ref().ok_or("database not open")?;
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        device_id: state.device_id.lock().ok().and_then(|g| g.clone()),
        schema_version: db.schema_version().map_err(|e| e.to_string())?,
        storage: "sqlite".to_string(),
    })
}

#[derive(Serialize)]
pub struct BsOut {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub weekday: u32,
    pub formatted_en: String,
    pub formatted_ne: String,
}

#[tauri::command]
fn ad_to_bs(year: i32, month: u32, day: u32) -> Result<BsOut, String> {
    let bs = calendar::ad_to_bs(AdDate { year, month, day }).map_err(|e| format!("{e:?}"))?;
    Ok(BsOut {
        year: bs.year,
        month: bs.month,
        day: bs.day,
        weekday: calendar::bs_weekday(bs).map_err(|e| format!("{e:?}"))?,
        formatted_en: calendar::format_bs_en(bs),
        formatted_ne: calendar::format_bs_ne(bs),
    })
}

#[tauri::command]
fn bs_to_ad(year: i32, month: u32, day: u32) -> Result<AdOut, String> {
    let ad = calendar::bs_to_ad(BsDate { year, month, day }).map_err(|e| format!("{e:?}"))?;
    Ok(AdOut { year: ad.year, month: ad.month, day: ad.day })
}

#[derive(Serialize)]
pub struct AdOut {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

#[tauri::command]
fn create_page(
    state: tauri::State<'_, AppState>,
    workspace_id: String,
    parent_id: Option<String>,
    title: String,
) -> Result<String, String> {
    let guard = state.db.lock().map_err(|_| "db lock poisoned".to_string())?;
    let db = guard.as_ref().ok_or("database not open")?;
    db.create_page(&workspace_id, parent_id.as_deref(), &title)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn search(state: tauri::State<'_, AppState>, query: String) -> Result<Vec<(String, String, String)>, String> {
    let guard = state.db.lock().map_err(|_| "db lock poisoned".to_string())?;
    let db = guard.as_ref().ok_or("database not open")?;
    db.search(&query).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .setup(|app| {
            // One SQLite database per device, in the app data directory.
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db = sutra_db::Db::open(&data_dir.join("sutra.db"))
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            let device_id = db
                .device_id()
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            // Ensure a default workspace exists on first run.
            app.manage(AppState {
                db: Mutex::new(Some(db)),
                device_id: Mutex::new(Some(device_id)),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![app_info, ad_to_bs, bs_to_ad, create_page, search])
        .run(tauri::generate_context!())
        .expect("error while running Sutra");
}
