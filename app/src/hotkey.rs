//! 全域快捷鍵:KDE Wayland 走 kglobalaccel(見 kde.rs),其他環境用 Tauri 的 global-shortcut。

use anyhow::Result;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::GlobalShortcutExt;

use crate::kde;

pub fn apply(app: &AppHandle, combo: &str) -> Result<()> {
    if kde::is_kde_wayland() {
        return kde::set_hotkey(combo);
    }
    let gs = app.global_shortcut();
    gs.unregister_all()?;
    gs.register(combo)?;
    Ok(())
}

/// 啟動時:KDE 的綁定是持久的,和設定不一致才重新註冊;其他平台每次啟動都要註冊。
pub fn on_startup(app: &AppHandle, combo: &str) -> Result<()> {
    if kde::is_kde_wayland() {
        if !kde::hotkey_matches(combo) {
            kde::set_hotkey(combo)?;
        }
        return Ok(());
    }
    apply(app, combo)
}
