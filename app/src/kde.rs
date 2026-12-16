//! KDE Plasma(Wayland)的全域快捷鍵。
//!
//! Wayland 不允許 app 自己攔全域按鍵,這裡放一個隱藏的 .desktop 檔(Exec = 本程式 --toggle),
//! 再透過 D-Bus 請 KWin 把快捷鍵綁給它。按下時 KWin 啟動它,
//! single-instance 外掛把 --toggle 轉交給常駐中的程式。
//!
//! 注意:Plasma 6 的快捷鍵服務在 KWin 裡面,只改 kglobalshortcutsrc 不會即時生效,
//! 一定要走 D-Bus(org.kde.kglobalaccel)。

use std::path::PathBuf;
use std::process::Command;

use anyhow::{Result, anyhow, bail};

pub const TOGGLE_DESKTOP: &str = "prompteverywhere-toggle.desktop";
const LEGACY_DESKTOP: &str = "kde-voice-input.desktop";

pub fn is_kde_wayland() -> bool {
    cfg!(target_os = "linux")
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_uppercase().contains("KDE"))
}

/// [component, action, component 顯示名稱, action 顯示名稱]
fn action_id(desktop: &str) -> [&str; 4] {
    if desktop == LEGACY_DESKTOP {
        [LEGACY_DESKTOP, "_launch", "Voice Input", "Voice Input"]
    } else {
        [TOGGLE_DESKTOP, "_launch", "隨地語音 Prompt", "開始/結束聆聽"]
    }
}

fn kglobalaccel(method: &str, signature: &str, args: &[String]) -> Result<String> {
    let out = Command::new("busctl")
        .args(["--user", "call", "org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel", method, signature])
        .args(args)
        .output()
        .map_err(|e| anyhow!("找不到 busctl:{e}"))?;
    if !out.status.success() {
        bail!("KDE 快捷鍵服務拒絕了 {method}:{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// 設定(或清空,keys 為空)某個動作的快捷鍵,立即生效,KWin 也會自己存檔。
fn set_keys(desktop: &str, keys: &[i32]) -> Result<()> {
    let mut args: Vec<String> = std::iter::once("4".to_owned()).chain(action_id(desktop).map(String::from)).collect();
    if keys.is_empty() {
        args.push("0".into());
    } else {
        args.push("1".into());
        args.push(keys.len().to_string());
        args.extend(keys.iter().map(i32::to_string));
    }
    kglobalaccel("setForeignShortcutKeys", "asa(ai)", &args)?;
    Ok(())
}

fn current_keys(desktop: &str) -> Vec<i32> {
    let args: Vec<String> = std::iter::once("4".to_owned()).chain(action_id(desktop).map(String::from)).collect();
    // 實際輸出:`a(ai) 1 4 268435528 0 0 0`(每組按鍵固定 4 格,空的補 0);沒綁定是 `a(ai) 0`
    kglobalaccel("shortcutKeys", "as", &args).map(|s| parse_keys(&s)).unwrap_or_default()
}

fn parse_keys(busctl_out: &str) -> Vec<i32> {
    let nums: Vec<i32> = busctl_out.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    let Some((&count, mut rest)) = nums.split_first() else { return Vec::new() };
    let mut keys = Vec::new();
    for _ in 0..count {
        let Some((&n, tail)) = rest.split_first() else { break };
        let n = (n as usize).min(tail.len());
        keys.extend(tail[..n].iter().copied().filter(|&k| k != 0));
        rest = &tail[n..];
    }
    keys
}

/// "Ctrl+Super+H" → Qt 的按鍵代碼(QKeyCombination::toCombined)。
pub fn to_qt(combo: &str) -> Option<i32> {
    let mut code: i32 = 0;
    let mut key = None;
    for part in combo.split('+') {
        match part {
            "Ctrl" => code |= 0x0400_0000,
            "Shift" => code |= 0x0200_0000,
            "Alt" => code |= 0x0800_0000,
            "Super" | "Meta" => code |= 0x1000_0000,
            k => key = Some(qt_key(k)?),
        }
    }
    Some(code | key?)
}

fn qt_key(k: &str) -> Option<i32> {
    if k.len() == 1 {
        let c = k.chars().next()?.to_ascii_uppercase();
        return c.is_ascii_alphanumeric().then_some(c as i32);
    }
    if let Some(n) = k.strip_prefix('F').and_then(|n| n.parse::<i32>().ok()).filter(|n| (1..=35).contains(n)) {
        return Some(0x0100_0030 + n - 1);
    }
    Some(match k {
        "Space" => 0x20,
        "Minus" => 0x2d,
        "Equal" => 0x3d,
        "Comma" => 0x2c,
        "Period" => 0x2e,
        "Slash" => 0x2f,
        "Semicolon" => 0x3b,
        "Quote" => 0x27,
        "BracketLeft" => 0x5b,
        "BracketRight" => 0x5d,
        "Backslash" => 0x5c,
        "Backquote" => 0x60,
        "Escape" => 0x0100_0000,
        "Tab" => 0x0100_0001,
        "Backspace" => 0x0100_0003,
        "Enter" => 0x0100_0004,
        "Insert" => 0x0100_0006,
        "Delete" => 0x0100_0007,
        "Pause" => 0x0100_0008,
        "Home" => 0x0100_0010,
        "End" => 0x0100_0011,
        "ArrowLeft" => 0x0100_0012,
        "ArrowUp" => 0x0100_0013,
        "ArrowRight" => 0x0100_0014,
        "ArrowDown" => 0x0100_0015,
        "PageUp" => 0x0100_0016,
        "PageDown" => 0x0100_0017,
        _ => return None,
    })
}

fn exec_path() -> String {
    // AppImage 的 current_exe 是暫時掛載點,要用 AppImage 檔本身
    std::env::var("APPIMAGE")
        .ok()
        .or_else(|| std::env::current_exe().ok().map(|p| p.display().to_string()))
        .unwrap_or_else(|| "prompteverywhere".into())
}

fn desktop_path() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(data.join("applications").join(TOGGLE_DESKTOP))
}

/// 註冊(或改)快捷鍵,立即生效。和舊版 kde-voice-input 搶同一組按鍵時,把舊版的綁定拿掉。
pub fn set_hotkey(combo: &str) -> Result<()> {
    let key = to_qt(combo).ok_or_else(|| anyhow!("KDE 不認得這組按鍵:{combo}"))?;
    let path = desktop_path().ok_or_else(|| anyhow!("找不到使用者資料夾"))?;
    std::fs::create_dir_all(path.parent().expect("has parent"))?;
    let exec = exec_path().replace('"', "\\\"");
    std::fs::write(
        &path,
        format!(
            "[Desktop Entry]\nType=Application\nName=隨地語音 Prompt:開始/結束聆聽\nName[en]=PromptEverywhere: toggle dictation\n\
             Exec=\"{exec}\" --toggle\nIcon=prompteverywhere\nNoDisplay=true\nStartupNotify=false\n"
        ),
    )?;
    // KWin 要從 sycoca 找到 .desktop 才知道按下時要執行什麼
    let _ = Command::new("kbuildsycoca6").output();

    if current_keys(LEGACY_DESKTOP).contains(&key) {
        set_keys(LEGACY_DESKTOP, &[])?;
    }
    let id: Vec<String> = std::iter::once("4".to_owned()).chain(action_id(TOGGLE_DESKTOP).map(String::from)).collect();
    kglobalaccel("doRegister", "as", &id)?;
    // 不能用 setForeignShortcutKeys:它只寫入按鍵,項目會停在 inactive,KWin 按下時直接忽略。
    // 要像 KDE 程式自己註冊一樣帶 SetPresent(2)|NoAutoloading(4)
    let mut args = id;
    args.extend(["1".into(), "1".into(), key.to_string(), "6".into()]);
    kglobalaccel("setShortcutKeys", "asa(ai)u", &args)?;
    if !is_active() {
        bail!("KDE 收下了快捷鍵但沒有啟用,請到 系統設定 → 快捷鍵 檢查「隨地語音 Prompt」");
    }
    Ok(())
}

fn is_active() -> bool {
    Command::new("busctl")
        .args(["--user", "call", "org.kde.kglobalaccel", "/component/prompteverywhere_toggle_desktop", "org.kde.kglobalaccel.Component", "isActive"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "b true")
}

/// KWin 裡實際生效的快捷鍵是否就是設定裡的這一組。
/// (舊版只寫設定檔不會生效,升級後兩邊可能不一致)
pub fn hotkey_matches(combo: &str) -> bool {
    to_qt(combo).is_some_and(|k| current_keys(TOGGLE_DESKTOP) == [k]) && is_active()
}

#[cfg(test)]
mod tests {
    use super::{parse_keys, to_qt};

    #[test]
    fn parses_live_busctl_output() {
        assert_eq!(parse_keys("a(ai) 1 4 268435528 0 0 0"), [268_435_528]);
        assert!(parse_keys("a(ai) 0").is_empty());
    }

    #[test]
    fn combos_to_qt_key_codes() {
        // 實測:KDE 回報 Meta+H = 268435528、F7 = 16777270
        assert_eq!(to_qt("Super+H"), Some(268_435_528));
        assert_eq!(to_qt("F7"), Some(16_777_270));
        assert_eq!(to_qt("Ctrl+Alt+Space"), Some(0x0400_0000 | 0x0800_0000 | 0x20));
        assert_eq!(to_qt("Ctrl+Shift+1"), Some(0x0600_0000 | 0x31));
        assert_eq!(to_qt("Ctrl+Mystery"), None);
    }
}
