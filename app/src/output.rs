//! 把文字放進剪貼簿,需要時模擬貼上。

use std::sync::Mutex;

use anyhow::{Result, anyhow};
use voice_core::settings::PasteShortcut;

static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

fn wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub fn copy(text: &str) -> Result<()> {
    // Wayland 上 wl-copy 會自己 fork 出來持有內容,最可靠
    if wayland() {
        use std::io::Write;
        if let Ok(mut child) = std::process::Command::new("wl-copy").stdin(std::process::Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(text.as_bytes())?;
            }
            if child.wait()?.success() {
                return Ok(());
            }
        }
    }
    // 其他情況用 arboard;Clipboard 留在記憶體裡,Linux 才不會在物件釋放時把內容一起帶走
    let mut slot = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_none() {
        *slot = Some(arboard::Clipboard::new()?);
    }
    slot.as_mut().expect("just set").set_text(text.to_owned())?;
    Ok(())
}

/// 模擬按下貼上鍵。失敗時文字仍在剪貼簿,由呼叫端提示使用者手動貼上。
pub fn paste(shortcut: PasteShortcut) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        // Wayland 不允許 app 模擬鍵盤,只能透過 ydotool 的 uinput 虛擬鍵盤
        let socket = find_ydotool_socket().ok_or_else(|| anyhow!("ydotool 沒有在執行"))?;
        let keys: &[&str] = match shortcut {
            PasteShortcut::Standard => &["29:1", "47:1", "47:0", "29:0"],
            PasteShortcut::Terminal => &["29:1", "42:1", "47:1", "47:0", "42:0", "29:0"],
        };
        let ok = std::process::Command::new("ydotool")
            .arg("key")
            .args(keys)
            .env("YDOTOOL_SOCKET", socket)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok { Ok(()) } else { Err(anyhow!("ydotool 無法使用")) }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = shortcut;
        Err(anyhow!("這個平台的自動貼上還在開發中"))
    }
}

#[cfg(target_os = "linux")]
fn find_ydotool_socket() -> Option<String> {
    if let Ok(s) = std::env::var("YDOTOOL_SOCKET") {
        return Some(s);
    }
    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
    [format!("{runtime}/.ydotool_socket"), "/tmp/.ydotool_socket".into()]
        .into_iter()
        .find(|p| std::path::Path::new(p).exists())
}
