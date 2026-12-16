//! 語音辨識服務。新增一個服務：實作 [`Provider`]、在 [`CATALOG`] 加一筆、在 [`build`] 接上。

mod deepgram;
mod openai;
mod soniox;
mod streaming;

pub use openai::pcm_to_wav;

use anyhow::{Result, bail};
use async_trait::async_trait;
use serde::Serialize;
use tokio::sync::mpsc;

use crate::settings::Settings;
use crate::sink::Event;

pub const SAMPLE_RATE: u32 = 16_000;
/// 100ms @ 16kHz s16le mono
pub const CHUNK_BYTES: usize = 3_200;

/// 16kHz s16le mono PCM;使用者結束錄音時 sender 被 drop,channel 關閉。
pub type AudioRx = mpsc::Receiver<Vec<u8>>;
pub type EventTx = mpsc::UnboundedSender<Event>;

#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> &'static str;
    /// true:邊講邊出字；false:錄完整段才送出辨識。
    fn streaming(&self) -> bool;
    /// 片段之間的連接字元：中日文不加空白。
    fn joiner(&self) -> &'static str {
        ""
    }
    async fn transcribe(&self, audio: AudioRx, events: EventTx) -> Result<()>;
}

/// 首次精靈依使用者的預算推薦：願意付費 → Soniox;不想花錢 → Deepgram 試用額度；離線 → 本機模型。
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// 付費，最穩定、CP 值最好
    Recommended,
    /// 註冊送試用額度，品質較差
    FreeTrial,
    /// 不用網路、不用 key
    Local,
    /// 進階：其他雲端服務
    Advanced,
}

/// 給設定介面與首次精靈用的服務說明。
#[derive(Debug, Clone, Serialize)]
pub struct ProviderInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub tier: Tier,
    /// 首次精靈卡片上的一句話。
    pub pitch: &'static str,
    /// false:還沒實作，介面顯示「即將推出」。
    pub available: bool,
    pub streaming: bool,
    pub summary: &'static str,
    pub signup_url: &'static str,
    pub default_model: &'static str,
    pub models: &'static [&'static str],
    pub supports_keywords: bool,
    pub supports_prompt: bool,
    pub needs_base_url: bool,
}

pub const CATALOG: &[ProviderInfo] = &[
    ProviderInfo {
        id: "soniox",
        name: "Soniox",
        tier: Tier::Recommended,
        pitch: "最準、最穩定，中英夾雜也沒問題。按用量付費，每小時約 US$0.12",
        available: true,
        streaming: true,
        summary: "即時字幕，同一句中英夾雜的表現好",
        signup_url: "https://console.soniox.com",
        default_model: "stt-rt-v5",
        models: &["stt-rt-v5"],
        supports_keywords: true,
        supports_prompt: false,
        needs_base_url: false,
    },
    ProviderInfo {
        id: "deepgram",
        name: "Deepgram",
        tier: Tier::FreeTrial,
        pitch: "註冊就送 US$200 試用額度，不用信用卡。中文準確度比 Soniox 差一些",
        available: true,
        streaming: true,
        summary: "即時字幕，反應快",
        signup_url: "https://console.deepgram.com/signup",
        default_model: "nova-3",
        models: &["nova-3", "nova-2"],
        supports_keywords: true,
        supports_prompt: false,
        needs_base_url: false,
    },
    ProviderInfo {
        id: "local_sensevoice",
        name: "本機模型（SenseVoice）",
        tier: Tier::Local,
        pitch: "完全免費、離線可用。一鍵下載約 170MB，講完才出字",
        available: false,
        streaming: false,
        summary: "在你的電腦上辨識，聲音不會上傳",
        signup_url: "",
        default_model: "sense-voice-small-int8",
        models: &["sense-voice-small-int8"],
        supports_keywords: false,
        supports_prompt: false,
        needs_base_url: false,
    },
    ProviderInfo {
        id: "openai",
        name: "OpenAI",
        tier: Tier::Advanced,
        pitch: "錄完整段才辨識，結束後多等 1–2 秒",
        available: true,
        streaming: false,
        summary: "錄完整段才辨識，結束後多等 1–2 秒",
        signup_url: "https://platform.openai.com/api-keys",
        default_model: "gpt-transcribe",
        models: &["gpt-transcribe", "gpt-4o-transcribe", "whisper-1"],
        supports_keywords: true,
        supports_prompt: true,
        needs_base_url: false,
    },
    ProviderInfo {
        id: "groq",
        name: "Groq",
        tier: Tier::Advanced,
        pitch: "Whisper large-v3，錄完才辨識但非常快、便宜",
        available: true,
        streaming: false,
        summary: "Whisper large-v3，錄完才辨識但非常快、便宜",
        signup_url: "https://console.groq.com/keys",
        default_model: "whisper-large-v3-turbo",
        models: &["whisper-large-v3-turbo", "whisper-large-v3"],
        supports_keywords: false,
        supports_prompt: true,
        needs_base_url: false,
    },
    ProviderInfo {
        id: "openai_compatible",
        name: "OpenAI 相容服務",
        tier: Tier::Advanced,
        pitch: "任何提供 /audio/transcriptions 的服務（自架 Whisper 伺服器等）",
        available: true,
        streaming: false,
        summary: "任何提供 /audio/transcriptions 的服務（自架 Whisper 伺服器等）",
        signup_url: "",
        default_model: "whisper-1",
        models: &[],
        supports_keywords: false,
        supports_prompt: true,
        needs_base_url: true,
    },
];

pub fn info(id: &str) -> Option<&'static ProviderInfo> {
    CATALOG.iter().find(|p| p.id == id)
}

/// 各 provider 共用的輸入。
#[derive(Debug, Clone)]
pub struct Common {
    pub api_key: String,
    pub model: String,
    pub language: String,
    pub keywords: Vec<String>,
    pub prompt: String,
    pub base_url: String,
}

impl Common {
    /// 主要語言 + 英文，讓模型預期中英夾雜。
    pub fn language_hints(&self) -> Vec<String> {
        let mut out = vec![self.language.to_ascii_lowercase()];
        if out[0] != "en" {
            out.push("en".into());
        }
        out
    }

    /// ISO 639-1,例如 zh-TW → zh。
    pub fn primary_language(&self) -> String {
        self.language.split('-').next().unwrap_or("").to_ascii_lowercase()
    }
}

pub fn build(settings: &Settings, id: &str) -> Result<Box<dyn Provider>> {
    let Some(meta) = info(id) else { bail!("未知的辨識服務：{id}") };
    let cfg = settings.provider_config(id);
    let api_key = settings.api_key(id);
    if !meta.available {
        bail!("{} 還在開發中", meta.name);
    }
    if api_key.is_empty() && meta.tier != Tier::Local && id != "openai_compatible" {
        bail!("{} 還沒設定 API key", meta.name);
    }
    let common = Common {
        api_key,
        model: if cfg.model.trim().is_empty() { meta.default_model.into() } else { cfg.model.trim().into() },
        language: settings.language.trim().to_owned(),
        keywords: settings.keywords.clone(),
        prompt: cfg.prompt.trim().to_owned(),
        base_url: cfg.base_url.trim().trim_end_matches('/').to_owned(),
    };
    Ok(match id {
        "deepgram" => Box::new(deepgram::Deepgram(common)),
        "soniox" => Box::new(soniox::Soniox(common)),
        "openai" => Box::new(openai::OpenAi::new("openai", "https://api.openai.com/v1", common)),
        "groq" => Box::new(openai::OpenAi::new("groq", "https://api.groq.com/openai/v1", common)),
        "openai_compatible" => {
            if common.base_url.is_empty() {
                bail!("OpenAI 相容服務需要填 base URL");
            }
            let base = common.base_url.clone();
            Box::new(openai::OpenAi::new("openai_compatible", &base, common))
        }
        _ => unreachable!("catalog 與 build 不同步：{id}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_ids_unique_and_tiers_ordered_for_onboarding() {
        let ids: std::collections::HashSet<_> = CATALOG.iter().map(|p| p.id).collect();
        assert_eq!(ids.len(), CATALOG.len());
        let tiers: Vec<_> = CATALOG.iter().map(|p| p.tier).take(3).collect();
        assert_eq!(tiers, [Tier::Recommended, Tier::FreeTrial, Tier::Local]);
    }

    #[test]
    fn every_available_provider_builds_with_a_key() {
        let mut s = Settings::default();
        for p in CATALOG {
            let cfg = s.providers.entry(p.id.into()).or_default();
            cfg.api_key = "k".into();
            cfg.base_url = "http://localhost:9000/v1".into();
        }
        for p in CATALOG.iter().filter(|p| p.available) {
            assert!(build(&s, p.id).is_ok(), "{}", p.id);
        }
    }
}
