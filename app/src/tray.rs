//! 系統匣圖示與選單。
//!
//! 選單:開始聆聽 / 最近 3 筆(點一下複製)/ 所有紀錄 / 辨識服務 ▸ / 設定 / 結束。
//! Linux 的 tray(AppIndicator)不回報左鍵點擊,點圖示一律打開選單。

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};
use voice_core::providers::CATALOG;

use crate::{AppState, dictation, output, windows};

const TRAY_ID: &str = "main";
const ICON: &[u8] = include_bytes!("../icons/tray.png");
const ICON_REC: &[u8] = include_bytes!("../icons/tray-recording.png");

pub fn create(app: &AppHandle) -> tauri::Result<TrayIcon> {
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(Image::from_bytes(ICON)?)
        .tooltip("隨地語音 Prompt")
        .menu(&build_menu(app)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            // Windows / macOS:左鍵點圖示直接開始/結束聆聽,右鍵才是選單
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                dictation::toggle(tray.app_handle());
            }
        })
        .build(app)
}

fn truncate(text: &str, max: usize) -> String {
    let one_line = text.replace('\n', " ");
    if one_line.chars().count() <= max {
        one_line
    } else {
        format!("{}…", one_line.chars().take(max).collect::<String>())
    }
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let st = app.state::<AppState>();
    let settings = st.settings();
    let recent: Vec<_> = st.history.lock().unwrap_or_else(|e| e.into_inner()).entries().iter().take(3).cloned().collect();
    let hotkey = settings.hotkey.replace("Super", if cfg!(target_os = "macos") { "Cmd" } else { "Meta" });
    let listening = dictation::is_running(app);

    let menu = Menu::new(app)?;
    let label = if listening { "結束聆聽" } else { "開始聆聽" };
    menu.append(&MenuItem::with_id(app, "toggle", label, true, Some(hotkey.as_str()).filter(|_| cfg!(not(target_os = "linux"))))?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    if recent.is_empty() {
        menu.append(&MenuItem::with_id(app, "none", "還沒有紀錄", false, None::<&str>)?)?;
    } else {
        menu.append(&MenuItem::with_id(app, "hint", "最近的紀錄(點一下複製)", false, None::<&str>)?)?;
        for e in &recent {
            menu.append(&MenuItem::with_id(app, format!("hist:{}", e.at_ms), truncate(&e.text, 28), true, None::<&str>)?)?;
        }
    }
    menu.append(&MenuItem::with_id(app, "history", "所有紀錄…", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;

    let providers = Submenu::with_id(app, "providers", "辨識服務", true)?;
    for p in CATALOG.iter().filter(|p| p.available) {
        let configured = !settings.api_key(p.id).is_empty() || p.id == "openai_compatible";
        let name = if configured { p.name.to_owned() } else { format!("{}(未設定)", p.name) };
        providers.append(&CheckMenuItem::with_id(app, format!("prov:{}", p.id), name, true, settings.provider == p.id, None::<&str>)?)?;
    }
    menu.append(&providers)?;
    menu.append(&MenuItem::with_id(app, "settings", "設定…", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "結束 隨地語音 Prompt", true, None::<&str>)?)?;
    Ok(menu)
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "toggle" => dictation::toggle(app),
        "history" => windows::open_settings(app, Some("history")),
        "settings" => windows::open_settings(app, None),
        "quit" => {
            dictation::cancel(app);
            app.exit(0);
        }
        _ if id.starts_with("hist:") => {
            let at: u64 = id[5..].parse().unwrap_or(0);
            let text = app.state::<AppState>().history.lock().unwrap_or_else(|e| e.into_inner()).entries().iter().find(|e| e.at_ms == at).map(|e| e.text.clone());
            if let Some(text) = text {
                if let Err(e) = output::copy(&text) {
                    dictation::notify(app, "複製失敗", &format!("{e:#}"));
                }
            }
        }
        _ if id.starts_with("prov:") => {
            let pid = &id[5..];
            let st = app.state::<AppState>();
            let mut s = st.settings();
            if s.api_key(pid).is_empty() && pid != "openai_compatible" {
                windows::open_settings(app, Some("provider"));
            } else {
                s.provider = pid.to_owned();
                st.save_settings(app, s);
            }
            refresh(app);
        }
        _ => {}
    }
}

/// 紀錄、服務、聆聽狀態改變後重建選單。
pub fn refresh(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY_ID), build_menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}

pub fn set_recording(app: &AppHandle, on: bool) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Ok(img) = Image::from_bytes(if on { ICON_REC } else { ICON }) {
            let _ = tray.set_icon(Some(img));
        }
    }
    refresh(app);
}
