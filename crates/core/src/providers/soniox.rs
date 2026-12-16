use anyhow::{Result, bail};
use async_trait::async_trait;
use futures_util::SinkExt;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::streaming::{self, Flow};
use super::{AudioRx, Common, EventTx, Provider, SAMPLE_RATE};
use crate::sink::Event;

pub struct Soniox(pub Common);

#[async_trait]
impl Provider for Soniox {
    fn id(&self) -> &'static str {
        "soniox"
    }

    fn streaming(&self) -> bool {
        true
    }

    async fn transcribe(&self, audio: AudioRx, events: EventTx) -> Result<()> {
        let c = &self.0;
        let mut ws = streaming::connect("wss://stt-rt.soniox.com/transcribe-websocket", &[]).await?;
        // Soniox 的 language_hints 只吃 ISO 639-1
        let mut hints = vec![c.primary_language()];
        if hints[0] != "en" {
            hints.push("en".into());
        }
        let mut config = json!({
            "api_key": c.api_key,
            "model": c.model,
            "audio_format": "pcm_s16le",
            "sample_rate": SAMPLE_RATE,
            "num_channels": 1,
            "language_hints": hints,
            "enable_endpoint_detection": true,
        });
        if !c.keywords.is_empty() {
            config["context"] = json!({ "terms": c.keywords });
        }
        ws.send(Message::Text(config.to_string().into())).await?;

        // 不用空 frame 收尾:那樣伺服器要約 20 秒才送 finished;
        // finalize 會在 0.3 秒內把待定的字確定並回 <fin>
        streaming::run(ws, audio, r#"{"type":"finalize"}"#.into(), |text| {
            let data: Value = serde_json::from_str(text)?;
            if let Some(code) = data.get("error_code").filter(|v| !v.is_null()) {
                bail!("Soniox {code}: {}", data["error_message"].as_str().unwrap_or(""));
            }
            // final token 只會送一次;non-final token 每則訊息都是完整的最新版本
            let (mut fin, mut interim) = (String::new(), String::new());
            for tok in data["tokens"].as_array().into_iter().flatten() {
                let t = tok["text"].as_str().unwrap_or("");
                match t {
                    "<fin>" => {
                        // finalize 完成,剩下的字都已確定
                        let _ = events.send(Event::update(fin, ""));
                        return Ok(Flow::Done);
                    }
                    "<end>" => {
                        let _ = events.send(Event::update(std::mem::take(&mut fin), ""));
                        let _ = events.send(Event::Pause);
                    }
                    _ if tok["is_final"].as_bool() == Some(true) => fin.push_str(t),
                    _ => interim.push_str(t),
                }
            }
            let _ = events.send(Event::update(fin, interim));
            Ok(if data["finished"].as_bool() == Some(true) { Flow::Done } else { Flow::Continue })
        })
        .await
    }
}
