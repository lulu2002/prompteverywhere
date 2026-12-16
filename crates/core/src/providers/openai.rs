//! OpenAI `/audio/transcriptions` 以及相容的服務(Groq、自架 Whisper 伺服器)。

use std::time::Duration;

use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use reqwest::multipart::{Form, Part};
use serde_json::Value;

use super::{AudioRx, Common, EventTx, Provider, SAMPLE_RATE};
use crate::sink::Event;

pub struct OpenAi {
    id: &'static str,
    base_url: String,
    common: Common,
}

impl OpenAi {
    pub fn new(id: &'static str, base_url: &str, common: Common) -> Self {
        Self { id, base_url: base_url.trim_end_matches('/').to_owned(), common }
    }

    fn form(&self, wav: Vec<u8>) -> Result<Form> {
        let c = &self.common;
        let mut form = Form::new()
            .text("model", c.model.clone())
            .text("response_format", "json")
            .part("file", Part::bytes(wav).file_name("audio.wav").mime_str("audio/wav")?);
        if !c.prompt.is_empty() {
            form = form.text("prompt", c.prompt.clone());
        }
        if c.model.starts_with("gpt-transcribe") || c.model.starts_with("gpt-live-transcribe") {
            for lang in c.language_hints() {
                form = form.text("languages[]", lang);
            }
            for k in &c.keywords {
                form = form.text("keywords[]", k.clone());
            }
        } else if !c.language.is_empty() {
            // whisper 系列只吃單一 ISO 639-1 語言
            form = form.text("language", c.primary_language());
        }
        Ok(form)
    }
}

pub fn pcm_to_wav(pcm: &[u8]) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut buf = std::io::Cursor::new(Vec::with_capacity(pcm.len() + 44));
    {
        let mut w = hound::WavWriter::new(&mut buf, spec).expect("in-memory wav");
        for s in pcm.chunks_exact(2) {
            w.write_sample(i16::from_le_bytes([s[0], s[1]])).expect("in-memory wav");
        }
        w.finalize().expect("in-memory wav");
    }
    buf.into_inner()
}

#[async_trait]
impl Provider for OpenAi {
    fn id(&self) -> &'static str {
        self.id
    }

    fn streaming(&self) -> bool {
        false
    }

    async fn transcribe(&self, mut audio: AudioRx, events: EventTx) -> Result<()> {
        let mut pcm = Vec::new();
        while let Some(chunk) = audio.recv().await {
            pcm.extend_from_slice(&chunk);
        }
        // 不到 0.25 秒,不值得送
        if pcm.len() < (SAMPLE_RATE as usize * 2) / 4 {
            return Ok(());
        }
        let mut req = reqwest::Client::new()
            .post(format!("{}/audio/transcriptions", self.base_url))
            .timeout(Duration::from_secs(60))
            .multipart(self.form(pcm_to_wav(&pcm))?);
        if !self.common.api_key.is_empty() {
            req = req.bearer_auth(&self.common.api_key);
        }
        let resp = req.send().await.context("連不上辨識服務")?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            let detail = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["error"]["message"].as_str().map(str::to_owned))
                .unwrap_or_else(|| body.chars().take(300).collect());
            bail!("{} HTTP {}: {detail}", self.id, status.as_u16());
        }
        let text: Value = serde_json::from_str(&body)?;
        let _ = events.send(Event::update(text["text"].as_str().unwrap_or("").trim(), ""));
        Ok(())
    }
}
