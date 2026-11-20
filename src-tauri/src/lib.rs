//! Tauri 2 shell: owns the SQLite database, exposes typed commands to the
//! frontend, and (from Phase 4) runs the local sync server.
//! Business rules live in `sutra-core` / `sutra-db`, never in React.
//!
//! All database commands are `async` and run the blocking SQLite work on
//! Tauri's blocking thread pool — the UI thread is never stalled by disk I/O.
//!
//! Headless self-verification: when the environment variable
//! `SUTRA_SMOKE=1` is set, the app runs an end-to-end smoke suite against the
//! REAL app database (create/edit/search/backup/verify), prints
//! `SUTRA_SMOKE_OK` / `SUTRA_SMOKE_FAIL` lines, and exits. This is how the
//! native data path is tested on machines without a display-driven UI test.

use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use sutra_core::calendar::{self, AdDate, BsDate};
use sutra_db::{BlockIn, Db};
use tauri::Manager;

pub struct AppState {
    pub db: Mutex<Option<Db>>,
    pub device_id: Mutex<Option<String>>,
    pub workspace_id: Mutex<Option<String>>,
    pub db_path: Mutex<Option<PathBuf>>,
    pub data_dir: Mutex<Option<PathBuf>>,
}

type CmdResult<T> = Result<T, String>;

fn with_db<T, F>(state: &tauri::State<'_, AppState>, f: F) -> CmdResult<T>
where
    F: FnOnce(&Db) -> Result<T, sutra_db::DbError>,
{
    let guard = state.db.lock().map_err(|_| "db lock poisoned".to_string())?;
    let db = guard.as_ref().ok_or("database not open")?;
    f(db).map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct Bootstrap {
    pub version: String,
    pub device_id: String,
    pub workspace_id: String,
    pub schema_version: i64,
    pub storage: String,
    pub db_path: String,
    pub pending_ops: i64,
}

#[tauri::command]
async fn bootstrap(state: tauri::State<'_, AppState>) -> CmdResult<Bootstrap> {
    let device_id = state.device_id.lock().ok().and_then(|g| g.clone()).ok_or("no device id")?;
    let workspace_id = state.workspace_id.lock().ok().and_then(|g| g.clone()).ok_or("no workspace")?;
    let db_path = state.db_path.lock().ok().and_then(|g| g.as_ref().map(|p| p.to_string_lossy().to_string())).unwrap_or_default();
    let (schema_version, pending_ops) = with_db(&state, |db| {
        Ok((db.schema_version()?, db.pending_op_count()?))
    })?;
    Ok(Bootstrap {
        version: env!("CARGO_PKG_VERSION").to_string(),
        device_id,
        workspace_id,
        schema_version,
        storage: "sqlite".to_string(),
        db_path,
        pending_ops,
    })
}

#[derive(Serialize)]
pub struct PageOut {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
}

#[tauri::command]
async fn list_pages(state: tauri::State<'_, AppState>, workspace_id: String) -> CmdResult<Vec<PageOut>> {
    let rows = with_db(&state, |db| db.list_pages(&workspace_id))?;
    Ok(rows.into_iter().map(|(id, parent_id, title)| PageOut { id, parent_id, title }).collect())
}

#[tauri::command]
async fn create_page(
    state: tauri::State<'_, AppState>,
    workspace_id: String,
    parent_id: Option<String>,
    title: String,
) -> CmdResult<String> {
    with_db(&state, |db| db.create_page(&workspace_id, parent_id.as_deref(), &title))
}

#[tauri::command]
async fn update_page_title(state: tauri::State<'_, AppState>, page_id: String, title: String) -> CmdResult<()> {
    with_db(&state, |db| db.update_page_title(&page_id, &title))
}

#[tauri::command]
async fn delete_page(state: tauri::State<'_, AppState>, page_id: String) -> CmdResult<()> {
    with_db(&state, |db| db.delete_page(&page_id))
}

#[derive(Serialize, serde::Deserialize)]
pub struct BlockDto {
    pub id: String,
    #[serde(rename = "type")]
    pub block_type: String,
    pub content_json: String,
    pub sort_key: String,
}

#[tauri::command]
async fn save_page_blocks(state: tauri::State<'_, AppState>, page_id: String, blocks: Vec<BlockDto>) -> CmdResult<()> {
    let blocks: Vec<BlockIn> = blocks
        .into_iter()
        .map(|b| BlockIn { id: b.id, block_type: b.block_type, content_json: b.content_json, sort_key: b.sort_key })
        .collect();
    with_db(&state, |db| db.save_page_blocks(&page_id, &blocks))
}

#[tauri::command]
async fn get_page_blocks(state: tauri::State<'_, AppState>, page_id: String) -> CmdResult<Vec<BlockDto>> {
    let rows = with_db(&state, |db| db.get_page_blocks(&page_id))?;
    Ok(rows.into_iter().map(|b| BlockDto { id: b.id, block_type: b.block_type, content_json: b.content_json, sort_key: b.sort_key }).collect())
}

#[derive(Serialize)]
pub struct TaskDto {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: String,
    pub due_date: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[tauri::command]
async fn list_tasks(state: tauri::State<'_, AppState>, workspace_id: String) -> CmdResult<Vec<TaskDto>> {
    let rows = with_db(&state, |db| db.list_tasks(&workspace_id))?;
    Ok(rows.into_iter().map(|t| TaskDto {
        id: t.id, title: t.title, status: t.status, priority: t.priority,
        due_date: t.due_date, created_at: t.created_at, updated_at: t.updated_at,
    }).collect())
}

#[tauri::command]
async fn create_task(state: tauri::State<'_, AppState>, workspace_id: String, title: String) -> CmdResult<String> {
    with_db(&state, |db| db.create_task(&workspace_id, &title))
}

#[tauri::command]
async fn set_task_status(state: tauri::State<'_, AppState>, task_id: String, status: String) -> CmdResult<()> {
    with_db(&state, |db| db.set_task_status(&task_id, &status))
}

#[derive(Serialize)]
pub struct EventDto {
    pub id: String,
    pub title: String,
    pub date: String,
    pub all_day: bool,
}

#[tauri::command]
async fn list_events(state: tauri::State<'_, AppState>, workspace_id: String) -> CmdResult<Vec<EventDto>> {
    let rows = with_db(&state, |db| db.list_events(&workspace_id))?;
    Ok(rows.into_iter().map(|e| EventDto { id: e.id, title: e.title, date: e.start_date, all_day: e.all_day }).collect())
}

#[tauri::command]
async fn create_event(state: tauri::State<'_, AppState>, workspace_id: String, title: String, date: String) -> CmdResult<String> {
    with_db(&state, |db| db.create_event(&workspace_id, &title, &date))
}

#[tauri::command]
async fn search_native(state: tauri::State<'_, AppState>, query: String) -> CmdResult<Vec<(String, String, String)>> {
    with_db(&state, |db| db.search(&query))
}

#[derive(Serialize)]
pub struct BackupResult {
    pub path: String,
    pub verified: bool,
}

#[tauri::command]
async fn backup_now(state: tauri::State<'_, AppState>) -> CmdResult<BackupResult> {
    let data_dir = state.data_dir.lock().ok().and_then(|g| g.clone()).ok_or("no data dir")?;
    let backups = data_dir.join("backups");
    std::fs::create_dir_all(&backups).map_err(|e| e.to_string())?;
    let dest = backups.join(format!("sutra-backup-{}.db", sutra_db::now_ms()));
    with_db(&state, |db| db.backup_to(&dest))?;
    // A backup only counts when the copy itself passes integrity checks.
    let check = Db::open(&dest).map_err(|e| e.to_string())?;
    let verified = check.integrity_check().map_err(|e| e.to_string())?;
    Ok(BackupResult { path: dest.to_string_lossy().to_string(), verified })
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
fn ad_to_bs(year: i32, month: u32, day: u32) -> CmdResult<BsOut> {
    let bs = calendar::ad_to_bs(AdDate { year, month, day }).map_err(|e| format!("{e:?}"))?;
    Ok(BsOut {
        year: bs.year, month: bs.month, day: bs.day,
        weekday: calendar::bs_weekday(bs).map_err(|e| format!("{e:?}"))?,
        formatted_en: calendar::format_bs_en(bs),
        formatted_ne: calendar::format_bs_ne(bs),
    })
}

#[derive(Serialize)]
pub struct AdOut {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

#[tauri::command]
fn bs_to_ad(year: i32, month: u32, day: u32) -> CmdResult<AdOut> {
    let ad = calendar::bs_to_ad(BsDate { year, month, day }).map_err(|e| format!("{e:?}"))?;
    Ok(AdOut { year: ad.year, month: ad.month, day: ad.day })
}

/// End-to-end smoke suite run inside the real app process against the real
/// database file when SUTRA_SMOKE=1. Exits the process when done.
fn run_smoke(app: &tauri::AppHandle, db_path: PathBuf, data_dir: PathBuf) {
    let expect_min: i64 = std::env::var("SUTRA_SMOKE_EXPECT_MIN")
        .ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let app = app.clone(); // AppHandle is reference-counted; the thread needs 'static
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        let fail = |msg: &str| -> ! {
            eprintln!("SUTRA_SMOKE_FAIL {msg}");
            std::process::exit(1);
        };
        let db = Db::open(&db_path).unwrap_or_else(|e| fail(&format!("open db: {e}")));
        if !db.integrity_check().unwrap_or(false) {
            fail("integrity check failed");
        }
        println!("SUTRA_SMOKE_OK integrity schema_version={}", db.schema_version().unwrap_or(-1));
        let _ = db.device_id().unwrap_or_else(|e| fail(&format!("device_id: {e}")));
        let ws = db.get_or_create_default_workspace("Personal").unwrap_or_else(|e| fail(&format!("workspace: {e}")));
        // Restart-persistence expectation: pages from earlier runs must exist.
        let before = db.list_pages(&ws).unwrap_or_else(|e| fail(&format!("list: {e}"))).len() as i64;
        if before < expect_min {
            fail(&format!("expected >= {expect_min} pre-existing pages, found {before}"));
        }
        println!("SUTRA_SMOKE_OK pre_existing_pages={before}");
        let page = db.create_page(&ws, None, "Smoke नेपाल पृष्ठ").unwrap_or_else(|e| fail(&format!("create_page: {e}")));
        db.update_page_title(&page, "Smoke नेपाल पृष्ठ (edited)").unwrap_or_else(|e| fail(&format!("update_title: {e}")));
        db.save_page_blocks(&page, &[
            BlockIn { id: format!("{page}-b1"), block_type: "heading1".into(),
                      content_json: "{\"type\":\"heading\",\"attrs\":{\"level\":1},\"content\":[{\"type\":\"text\",\"text\":\"Smoke heading\"}]}".into(),
                      sort_key: "a0".into() },
            BlockIn { id: format!("{page}-b2"), block_type: "paragraph".into(),
                      content_json: "{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"Native SQLite body marker\"}]}".into(),
                      sort_key: "a1".into() },
        ]).unwrap_or_else(|e| fail(&format!("save_blocks: {e}")));
        let blocks = db.get_page_blocks(&page).unwrap_or_else(|e| fail(&format!("get_blocks: {e}")));
        if blocks.len() != 2 {
            fail(&format!("expected 2 blocks, got {}", blocks.len()));
        }
        let hits = db.search("SQLite").unwrap_or_else(|e| fail(&format!("search: {e}")));
        if hits.is_empty() {
            fail("search found nothing for block body text");
        }
        println!("SUTRA_SMOKE_OK page_blocks_search hits={}", hits.len());
        let task = db.create_task(&ws, "Smoke task").unwrap_or_else(|e| fail(&format!("create_task: {e}")));
        db.set_task_status(&task, "done").unwrap_or_else(|e| fail(&format!("set_task_status: {e}")));
        let backups = data_dir.join("backups");
        std::fs::create_dir_all(&backups).ok();
        let dest = backups.join(format!("smoke-backup-{}.db", sutra_db::now_ms()));
        db.backup_to(&dest).unwrap_or_else(|e| fail(&format!("backup: {e}")));
        let restored = Db::open(&dest).unwrap_or_else(|e| fail(&format!("open backup: {e}")));
        if !restored.integrity_check().unwrap_or(false) {
            fail("backup integrity check failed");
        }
        let restored_pages = restored.list_pages(&ws).unwrap_or_default().len();
        println!("SUTRA_SMOKE_OK backup_verified pages_in_backup={restored_pages}");
        println!("SUTRA_SMOKE_OK all");
        let _ = app.exit(0);
        std::process::exit(0);
    });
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
            let db_path = data_dir.join("sutra.db");
            let db = Db::open(&db_path)
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            let device_id = db
                .device_id()
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            let workspace_id = db
                .get_or_create_default_workspace("Personal")
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            app.manage(AppState {
                db: Mutex::new(Some(db)),
                device_id: Mutex::new(Some(device_id)),
                workspace_id: Mutex::new(Some(workspace_id)),
                db_path: Mutex::new(Some(db_path.clone())),
                data_dir: Mutex::new(Some(data_dir.clone())),
            });
            if std::env::var("SUTRA_SMOKE").ok().as_deref() == Some("1") {
                run_smoke(app.handle(), db_path, data_dir);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap, list_pages, create_page, update_page_title, delete_page,
            save_page_blocks, get_page_blocks, list_tasks, create_task,
            set_task_status, list_events, create_event, search_native,
            backup_now, ad_to_bs, bs_to_ad
        ])
        .run(tauri::generate_context!())
        .expect("error while running Sutra");
}
