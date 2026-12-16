use anyhow::Result;
use async_trait::async_trait;
use serde_json::Value;

use super::streaming::{self, Flow};
use super::{AudioRx, Common, EventTx, Provider, SAMPLE_RATE};
use crate::sink::Event;

pub struct Deepgram(pub Common);

#[async_trait]
impl Provider for Deepgram {
    fn id(&self) -> &'static str {
        "deepgram"
    }

    fn streaming(&self) -> bool {
        true
    }

    fn joiner(&self) -> &'static str {
        let lang = self.0.language.to_ascii_lowercase();
        if lang.starts_with("zh") || lang.starts_with("ja") { "" } else { " " }
    }

    async fn transcribe(&self, audio: AudioRx, events: EventTx) -> Result<()> {
        let c = &self.0;
        let mut url = url::Url::parse("wss://api.deepgram.com/v1/listen")?;
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("model", &c.model)
                .append_pair("language", &c.language)
                .append_pair("encoding", "linear16")
                .append_pair("sample_rate", &SAMPLE_RATE.to_string())
                .append_pair("channels", "1")
                .append_pair("interim_results", "true")
                .append_pair("smart_format", "true")
                .append_pair("punctuate", "true");
            // keyterm 只有 nova-3 支援
            if c.model.starts_with("nova-3") {
                for k in &c.keywords {
                    q.append_pair("keyterm", k);
                }
            }
        }
        let ws = streaming::connect(url.as_str(), &[("Authorization", format!("Token {}", c.api_key))]).await?;

        streaming::run(ws, audio, r#"{"type":"CloseStream"}"#.into(), |text| {
            let data: Value = serde_json::from_str(text)?;
            if data["type"] != "Results" {
                return Ok(Flow::Continue);
            }
            let transcript = data["channel"]["alternatives"][0]["transcript"].as_str().unwrap_or("").to_owned();
            if data["is_final"].as_bool() == Some(true) {
                let _ = events.send(Event::update(transcript, ""));
                if data["speech_final"].as_bool() == Some(true) {
                    let _ = events.send(Event::Pause);
                }
            } else {
                let _ = events.send(Event::update("", transcript));
            }
            Ok(Flow::Continue)
        })
        .await
    }
}
