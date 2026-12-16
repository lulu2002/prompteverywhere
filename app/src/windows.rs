//! 三種視窗:聆聽 popup(常駐、隱藏)、設定、首次精靈。

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const POPUP: &str = "popup";
pub const SETTINGS: &str = "settings";
pub const ONBOARDING: &str = "onboarding";

/// 啟動時就建好、藏起來:按快捷鍵時不用等 WebView 載入。
pub fn create_popup(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let builder = WebviewWindowBuilder::new(app, POPUP, WebviewUrl::App("popup.html".into()))
        .title("隨地語音 Prompt")
        .inner_size(520.0, 150.0)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .focused(true);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.transparent(true);
    builder.build()
}

pub fn show_popup(app: &AppHandle) {
    let w = match app.get_webview_window(POPUP) {
        Some(w) => w,
        None => match create_popup(app) {
            Ok(w) => w,
            Err(e) => return eprintln!("聆聽視窗建立失敗:{e}"),
        },
    };
    let _ = w.show();
    let _ = w.set_focus();
}

pub fn hide_popup(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(POPUP) {
        let _ = w.hide();
    }
}

fn open(app: &AppHandle, label: &str, url: String, title: &str, size: (f64, f64)) {
    if let Some(w) = app.get_webview_window(label) {
        if label == SETTINGS {
            // 已開著:切到指定分頁
            let _ = w.eval(format!("location.hash = {:?}; location.reload()", url.split_once('#').map(|x| x.1).unwrap_or("")));
        }
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let result = WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .title(title)
        .inner_size(size.0, size.1)
        .min_inner_size(560.0, 480.0)
        .center()
        .build();
    if let Err(e) = result {
        eprintln!("{title} 視窗建立失敗:{e}");
    }
}

/// `section`:設定的分頁,例如 "history"、"provider"。
pub fn open_settings(app: &AppHandle, section: Option<&str>) {
    let url = match section {
        Some(s) => format!("settings.html#{s}"),
        None => "settings.html".into(),
    };
    open(app, SETTINGS, url, "隨地語音 Prompt 設定", (880.0, 640.0));
}

pub fn open_onboarding(app: &AppHandle) {
    open(app, ONBOARDING, "onboarding.html".into(), "歡迎使用 隨地語音 Prompt", (760.0, 640.0));
}
