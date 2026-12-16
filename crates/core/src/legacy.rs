//! 從舊版 Python 工具的 `config.ini` 轉移設定(kde-voice-input / deepgram-dictate)。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::settings::{PasteShortcut, Settings};

/// 舊版設定檔位置(只有 Linux 有舊版)。
pub fn find_legacy_config() -> Option<PathBuf> {
    let base = directories::BaseDirs::new()?.home_dir().join(".config");
    ["kde-voice-input", "deepgram-dictate"]
        .iter()
        .map(|name| base.join(name).join("config.ini"))
        .find(|p| p.exists())
}

type Ini = HashMap<(String, String), String>;

/// 和 Python configparser 一致的最小子集:`;`/`#` 註解、縮排的續行接成多行值。
fn parse_ini(text: &str) -> Ini {
    let mut out = Ini::new();
    let mut section = String::new();
    let mut last: Option<(String, String)> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if raw.starts_with([' ', '\t']) {
            if let Some(key) = &last {
                let v = out.get_mut(key).expect("last key exists");
                v.push('\n');
                v.push_str(line);
            }
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_owned();
            last = None;
        } else if let Some((k, v)) = line.split_once('=') {
            let key = (section.clone(), k.trim().to_ascii_lowercase());
            out.insert(key.clone(), v.trim().to_owned());
            last = Some(key);
        }
    }
    out
}

fn get<'a>(ini: &'a Ini, section: &str, key: &str) -> Option<&'a str> {
    ini.get(&(section.to_owned(), key.to_owned()))
        .map(String::as_str)
        .filter(|v| !v.is_empty() && *v != "YOUR_API_KEY_HERE")
}

fn boolean(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "1" | "yes" | "true" | "on" => Some(true),
        "0" | "no" | "false" | "off" => Some(false),
        _ => None,
    }
}

fn list(v: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for item in v.split([',', '\n']).map(str::trim).filter(|s| !s.is_empty()) {
        if !seen.iter().any(|s: &String| s == item) {
            seen.push(item.to_owned());
        }
    }
    seen
}

pub fn migrate(path: &Path) -> Result<Settings> {
    Ok(migrate_text(&std::fs::read_to_string(path)?))
}

pub fn migrate_text(text: &str) -> Settings {
    let ini = parse_ini(text);
    let mut s = Settings::default();

    // 新版 [general];最早的 deepgram-dictate 把語言放在 [deepgram]
    // 舊版沒寫 provider 時預設是 deepgram,不能套用新版的預設
    s.provider = get(&ini, "general", "provider").unwrap_or("deepgram").to_ascii_lowercase();
    if let Some(v) = get(&ini, "general", "language").or(get(&ini, "deepgram", "language")) {
        s.language = v.to_owned();
    }
    if let Some(v) = get(&ini, "general", "keywords") {
        s.keywords = list(v);
    }
    let general_bool = |key: &str| {
        get(&ini, "general", key).or(get(&ini, "deepgram", key)).and_then(boolean)
    };
    if let Some(b) = general_bool("newline_on_pause") {
        s.newline_on_pause = b;
    }
    if let Some(b) = general_bool("traditional_chinese") {
        s.traditional_chinese = b;
    }

    for id in ["deepgram", "soniox", "openai"] {
        let cfg = s.providers.entry(id.to_owned()).or_default();
        for (key, field) in [
            ("api_key", &mut cfg.api_key),
            ("model", &mut cfg.model),
            ("prompt", &mut cfg.prompt),
        ] {
            if let Some(v) = get(&ini, id, key) {
                *field = v.to_owned();
            }
        }
    }
    s.providers.retain(|_, c| *c != Default::default());

    if let Some(b) = get(&ini, "focus", "pause_media").and_then(boolean) {
        s.focus.pause_media = b;
    }
    if let Some(b) = get(&ini, "focus", "mute_output").and_then(boolean) {
        s.focus.mute_output = b;
    }
    if let Some(v) = ini.get(&("focus".into(), "mute_mic_apps".into())) {
        s.focus.mute_mic_apps = list(&v.to_ascii_lowercase());
    }
    if let Some(v) = get(&ini, "ui", "opacity").and_then(|v| v.parse::<f32>().ok()) {
        s.ui.opacity = v.clamp(0.0, 1.0);
    }
    if let Some(b) = get(&ini, "ui", "show_live_transcript").and_then(boolean) {
        s.ui.show_live_transcript = b;
    }
    if let Some(b) = get(&ini, "paste", "auto_paste").and_then(boolean) {
        s.paste.auto_paste = b;
    }
    if let Some(v) = get(&ini, "paste", "key_sequence") {
        // 42 = 左 Shift:舊版終端機用的 Ctrl+Shift+V 序列
        if v.split_whitespace().any(|k| k.starts_with("42:")) {
            s.paste.shortcut = PasteShortcut::Terminal;
        }
    }
    if let Some(v) = get(&ini, "paste", "delay_ms").and_then(|v| v.parse().ok()) {
        s.paste.delay_ms = v;
    }
    // 舊版用過就代表已經設定好,不要再跑首次精靈(但 key 沒填的話仍需要)
    s.onboarding_completed = !s.api_key(&s.provider.clone()).is_empty();
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
[general]
provider = soniox
language = zh-TW
; 註解
keywords =
    ItemsAdder, Nexo
    BetterHud
newline_on_pause = false

[deepgram]
api_key = YOUR_API_KEY_HERE
model = nova-3

[soniox]
api_key = sk-123
model = stt-rt-v5

[focus]
mute_mic_apps =

[ui]
opacity = 0.7

[paste]
auto_paste = true
key_sequence = 29:1 42:1 47:1 47:0 42:0 29:0
";

    #[test]
    fn migrates_every_option() {
        let s = migrate_text(SAMPLE);
        assert_eq!(s.provider, "soniox");
        assert_eq!(s.keywords, ["ItemsAdder", "Nexo", "BetterHud"]);
        assert!(!s.newline_on_pause);
        assert_eq!(s.providers["soniox"].api_key, "sk-123");
        assert_eq!(s.providers["deepgram"].api_key, "");
        assert!(s.focus.mute_mic_apps.is_empty());
        assert_eq!(s.ui.opacity, 0.7);
        assert!(s.paste.auto_paste);
        assert_eq!(s.paste.shortcut, PasteShortcut::Terminal);
        assert!(s.onboarding_completed || std::env::var("SONIOX_API_KEY").is_ok());
    }

    #[test]
    fn oldest_deepgram_dictate_layout() {
        let s = migrate_text("[deepgram]\napi_key = dg\nlanguage = en\n");
        assert_eq!(s.language, "en");
        assert_eq!(s.provider, "deepgram");
        assert_eq!(s.providers["deepgram"].api_key, "dg");
    }
}
