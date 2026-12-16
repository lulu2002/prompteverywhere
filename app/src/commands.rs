//! 前端 `api.js` 呼叫的 command,一個 command 對應一個 api 函式。

use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::{mpsc, oneshot};
use voice_core::history::Entry;
use voice_core::providers::{self, CATALOG, CHUNK_BYTES, ProviderInfo};
use voice_core::settings::{ProviderConfig, Settings};

use crate::{AppState, dictation, hotkey, output, tray};

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Serialize)]
pub struct Features {
    mute_mic_apps: bool,
    /// "full" / "partial"
    pause_media: &'static str,
    /// "ok" / "needs_setup"
    auto_paste: &'static str,
}

#[derive(Serialize)]
pub struct PlatformInfo {
    os: &'static str,
    desktop: String,
    wayland: bool,
    features: Features,
}

#[tauri::command]
pub fn platform_info() -> PlatformInfo {
    let os = if cfg!(target_os = "windows") { "windows" } else if cfg!(target_os = "macos") { "macos" } else { "linux" };
    let wayland = os == "linux" && std::env::var_os("WAYLAND_DISPLAY").is_some();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').next().unwrap_or("").to_owned();
    PlatformInfo {
        os,
        desktop: if desktop.is_empty() { "桌面".into() } else { desktop },
        wayland,
        features: Features {
            mute_mic_apps: os == "linux",
            pause_media: if os == "macos" { "partial" } else { "full" },
            auto_paste: if wayland { "needs_setup" } else { "ok" },
        },
    }
}

#[tauri::command]
pub fn catalog() -> Vec<&'static ProviderInfo> {
    CATALOG.iter().collect()
}

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> Settings {
    state.settings()
}

#[tauri::command]
pub fn save_settings(app: AppHandle, state: State<AppState>, settings: Settings) {
    state.save_settings(&app, settings);
}

#[derive(Serialize)]
pub struct Verify {
    ok: bool,
    message: String,
}

/// 送 0.5 秒的靜音過去:key 錯、網址錯、模型名稱錯都會在這裡現形。
#[tauri::command]
pub async fn verify_provider(state: State<'_, AppState>, id: String, cfg: ProviderConfig) -> CmdResult<Verify> {
    let mut s = state.settings();
    s.providers.insert(id.clone(), cfg);
    let provider = match providers::build(&s, &id) {
        Ok(p) => p,
        Err(e) => return Ok(Verify { ok: false, message: format!("{e:#}") }),
    };
    let (tx, rx) = mpsc::channel(16);
    tokio::spawn(async move {
        for _ in 0..5 {
            if tx.send(vec![0u8; CHUNK_BYTES]).await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    let (etx, _erx) = mpsc::unbounded_channel();
    let result = tokio::time::timeout(Duration::from_secs(20), provider.transcribe(rx, etx)).await;
    Ok(match result {
        Ok(Ok(())) => Verify { ok: true, message: "連線成功".into() },
        Ok(Err(e)) => Verify { ok: false, message: format!("{e:#}") },
        Err(_) => Verify { ok: false, message: "等太久沒有回應,請檢查網路".into() },
    })
}

#[derive(Serialize)]
pub struct HotkeyResult {
    ok: bool,
    message: String,
}

#[tauri::command]
pub fn set_hotkey(app: AppHandle, state: State<AppState>, hotkey: String) -> HotkeyResult {
    let mut s = state.settings();
    s.hotkey = hotkey;
    let result = hotkey::apply(&app, &s.hotkey);
    state.save_settings(&app, s);
    match result {
        Ok(()) => HotkeyResult { ok: true, message: String::new() },
        Err(e) => HotkeyResult { ok: false, message: format!("{e:#}") },
    }
}

#[tauri::command]
pub fn history_list(state: State<AppState>) -> Vec<Entry> {
    state.history.lock().unwrap_or_else(|e| e.into_inner()).entries().to_vec()
}

#[tauri::command]
pub fn history_copy(state: State<AppState>, at_ms: u64) -> CmdResult<()> {
    let text = state.history.lock().unwrap_or_else(|e| e.into_inner()).entries().iter().find(|e| e.at_ms == at_ms).map(|e| e.text.clone());
    output::copy(&text.ok_or("找不到這筆紀錄")?).map_err(err)
}

#[tauri::command]
pub fn history_delete(app: AppHandle, state: State<AppState>, at_ms: u64) -> CmdResult<()> {
    state.history.lock().unwrap_or_else(|e| e.into_inner()).remove(at_ms).map_err(err)?;
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
pub fn history_clear(app: AppHandle, state: State<AppState>) -> CmdResult<()> {
    state.history.lock().unwrap_or_else(|e| e.into_inner()).clear().map_err(err)?;
    tray::refresh(&app);
    Ok(())
}

#[tauri::command]
pub fn open_url(app: AppHandle, url: String) -> CmdResult<()> {
    if !url.starts_with("https://") {
        return Err("只能開啟 https 網址".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(err)
}

#[tauri::command]
pub fn download_local_model() -> CmdResult<()> {
    Err("本機模型還在開發中".into())
}

/// 首次精靈的「試講」:等到使用者按停止、辨識完才回傳。
#[tauri::command]
pub async fn start_test_dictation(app: AppHandle) -> CmdResult<String> {
    let (tx, rx) = oneshot::channel();
    dictation::start(&app, dictation::Mode::Test, Some(tx)).map_err(|e| format!("{e:#}"))?;
    Ok(rx.await.unwrap_or_default())
}

#[tauri::command]
pub fn stop_test_dictation(app: AppHandle) {
    dictation::finish(&app);
}

#[tauri::command]
pub fn finish_onboarding(app: AppHandle, state: State<AppState>) {
    let mut s = state.settings();
    s.onboarding_completed = true;
    state.save_settings(&app, s);
}

#[tauri::command]
pub fn finish_dictation(app: AppHandle) {
    dictation::finish(&app);
}

#[tauri::command]
pub fn cancel_dictation(app: AppHandle) {
    dictation::cancel(&app);
}

/// 設定改了:通知所有視窗(聆聽視窗要換主題)。
pub fn broadcast_settings(app: &AppHandle, s: &Settings) {
    let _ = app.emit("settings_changed", s);
}
