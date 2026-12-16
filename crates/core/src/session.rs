//! 一次語音輸入:把音訊送進 provider,把事件組成文字,並把畫面要顯示的東西回報出去。

use std::time::Instant;

use anyhow::Result;
use tokio::sync::mpsc;

use crate::providers::{AudioRx, Provider};
use crate::sink::TextSink;
use crate::zh::ZhConverter;

/// 給 UI 顯示的即時字幕(已經轉好繁體)。
#[derive(Debug, Clone, PartialEq)]
pub struct Transcript {
    pub final_text: String,
    pub interim: String,
}

pub struct Outcome {
    pub text: String,
    pub duration_ms: u64,
    /// provider 出錯時仍保留已辨識的部分。
    pub error: Option<String>,
}

pub struct Session {
    pub newline_on_pause: bool,
    pub converter: Option<ZhConverter>,
}

impl Session {
    pub async fn run(
        &self,
        provider: &dyn Provider,
        audio: AudioRx,
        mut on_transcript: impl FnMut(Transcript) + Send,
    ) -> Outcome {
        let started = Instant::now();
        let convert = |s: &str| match &self.converter {
            Some(c) => c.convert(s),
            None => s.to_owned(),
        };
        let mut sink = TextSink::new(provider.joiner(), self.newline_on_pause);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let work = provider.transcribe(audio, tx);
        tokio::pin!(work);

        let result: Result<()> = loop {
            tokio::select! {
                res = &mut work => break res,
                Some(ev) = rx.recv() => {
                    sink.apply(ev);
                    on_transcript(Transcript { final_text: convert(&sink.final_text()), interim: convert(sink.interim()) });
                }
            }
        };
        // provider 結束前送出、還沒處理的事件
        while let Ok(ev) = rx.try_recv() {
            sink.apply(ev);
        }
        Outcome {
            text: convert(&sink.combined()),
            duration_ms: started.elapsed().as_millis() as u64,
            error: result.err().map(|e| format!("{e:#}")),
        }
    }
}
