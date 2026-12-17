//! 使用者設定:GUI 讀寫這一份,不再要求使用者手改 config.ini。
//!
//! 每個欄位都有預設值(`#[serde(default)]`),舊版本存下來的檔案少欄位也讀得進來。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::APP_ID;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// 目前使用的辨識服務 id(見 [`crate::providers::CATALOG`])。
    pub provider: String,
    /// BCP-47,例如 zh-TW、en。
    pub language: String,
    /// 常講的專有名詞,提示辨識模型。
    pub keywords: Vec<String>,
    /// 講話停頓(一句結束)後自動換行(僅串流 provider)。
    pub newline_on_pause: bool,
    /// language 為 zh-TW / zh-HK 時,輸出轉成當地繁體用語。
    pub traditional_chinese: bool,
    /// 連續幾分鐘沒聲音就自動結束錄音(忘了按停止時不要一直計費);0 = 不自動結束。
    pub idle_stop_minutes: u32,
    /// 各服務的 key / 模型,以 provider id 為鍵。
    pub providers: BTreeMap<String, ProviderConfig>,
    pub hotkey: String,
    pub focus: FocusSettings,
    pub ui: UiSettings,
    pub paste: PasteSettings,
    pub history: HistorySettings,
    pub launch_at_login: bool,
    /// 首次啟動精靈是否已完成。
    pub onboarding_completed: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProviderConfig {
    pub api_key: String,
    /// 空字串 = 用該服務的預設模型。
    pub model: String,
    /// 描述你通常在講什麼(僅部分服務支援)。
    pub prompt: String,
    /// 只有「OpenAI 相容」服務需要填。
    pub base_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FocusSettings {
    /// 錄音時暫停正在播放的音樂/影片,結束後恢復。
    pub pause_media: bool,
    /// 錄音時把耳機/喇叭靜音,結束後恢復。
    pub mute_output: bool,
    /// 錄音時把這些 app 的麥克風靜音(比對程式名稱)。
    pub mute_mic_apps: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// 跟著系統的淺色/深色
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct UiSettings {
    /// 所有視窗(精靈、設定、聆聽視窗)的主題。
    pub theme: Theme,
    /// popup 背景不透明度 0.0–1.0(文字不受影響)。
    pub opacity: f32,
    /// 聆聽視窗的字幕字級(px)。
    pub font_size: u8,
    pub show_live_transcript: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PasteShortcut {
    /// Ctrl+V(macOS 為 Cmd+V)
    Standard,
    /// Ctrl+Shift+V,Linux 終端機用
    Terminal,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PasteSettings {
    /// false:結束後文字放進剪貼簿,自行貼上;true:自動模擬貼上。
    pub auto_paste: bool,
    pub shortcut: PasteShortcut,
    /// popup 關閉後等焦點回到原視窗的毫秒數。
    pub delay_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct HistorySettings {
    pub enabled: bool,
    pub max_entries: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            provider: "soniox".into(),
            language: "zh-TW".into(),
            keywords: Vec::new(),
            newline_on_pause: true,
            traditional_chinese: true,
            idle_stop_minutes: 3,
            providers: BTreeMap::new(),
            hotkey: default_hotkey().into(),
            focus: FocusSettings::default(),
            ui: UiSettings::default(),
            paste: PasteSettings::default(),
            history: HistorySettings::default(),
            launch_at_login: true,
            onboarding_completed: false,
        }
    }
}

impl Default for FocusSettings {
    fn default() -> Self {
        Self {
            pause_media: true,
            mute_output: true,
            mute_mic_apps: ["legcord", "discord", "vesktop"].map(String::from).to_vec(),
        }
    }
}

impl Default for UiSettings {
    fn default() -> Self {
        Self { theme: Theme::System, opacity: 0.88, font_size: 15, show_live_transcript: true }
    }
}

impl Default for PasteSettings {
    fn default() -> Self {
        Self { auto_paste: false, shortcut: PasteShortcut::Standard, delay_ms: 250 }
    }
}

impl Default for HistorySettings {
    fn default() -> Self {
        Self { enabled: true, max_entries: 500 }
    }
}

fn default_hotkey() -> &'static str {
    // Windows 的 Win+H 是系統內建的語音輸入,註冊不到
    if cfg!(target_os = "macos") {
        "Alt+Space"
    } else if cfg!(target_os = "windows") {
        "Ctrl+Alt+Space"
    } else {
        "Super+H"
    }
}

impl Settings {
    pub fn provider_config(&self, id: &str) -> ProviderConfig {
        self.providers.get(id).cloned().unwrap_or_default()
    }

    /// key 也可用環境變數 `<PROVIDER>_API_KEY` 給(開發、CI 用)。
    pub fn api_key(&self, id: &str) -> String {
        let env = format!("{}_API_KEY", id.to_ascii_uppercase());
        std::env::var(env)
            .ok()
            .filter(|k| !k.trim().is_empty())
            .unwrap_or_else(|| self.provider_config(id).api_key)
            .trim()
            .to_owned()
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("讀取 {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("解析 {}", path.display()))
    }

    /// 先寫暫存檔再 rename:寫到一半當機不會留下壞掉的設定檔。
    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        restrict_permissions(&tmp);
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// 讀取設定;第一次啟動時若有舊版 config.ini 就轉移過來。
    pub fn load_or_migrate() -> Result<Self> {
        let path = settings_path();
        if path.exists() {
            return Self::load_from(&path);
        }
        let settings = crate::legacy::find_legacy_config()
            .and_then(|p| crate::legacy::migrate(&p).ok())
            .unwrap_or_default();
        settings.save_to(&path)?;
        Ok(settings)
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&settings_path())
    }
}

/// 設定檔裡有 API key,只讓自己讀。
fn restrict_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

pub fn config_dir() -> PathBuf {
    directories::ProjectDirs::from("", "", APP_ID)
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".").join(APP_ID))
}

pub fn data_dir() -> PathBuf {
    directories::ProjectDirs::from("", "", APP_ID)
        .map(|d| d.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".").join(APP_ID))
}

pub fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_missing_fields_use_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut s = Settings::default();
        s.keywords = vec!["ItemsAdder".into()];
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path).unwrap(), s);

        std::fs::write(&path, r#"{"provider":"soniox","ui":{"opacity":0.5}}"#).unwrap();
        let s = Settings::load_from(&path).unwrap();
        assert_eq!(s.provider, "soniox");
        assert_eq!(s.ui.opacity, 0.5);
        assert!(s.ui.show_live_transcript);
        assert_eq!(s.history.max_entries, 500);
        assert_eq!(s.idle_stop_minutes, 3);
    }
}
