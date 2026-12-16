//! 用所有已填 key 的 provider 辨識同一批錄音,並排比較(對應舊版 --compare)。
//!
//!   cargo run -p voice-core --example compare -- clip1.wav clip2.wav

use std::time::{Duration, Instant};

use voice_core::providers::{self, CATALOG, CHUNK_BYTES, SAMPLE_RATE};
use voice_core::session::Session;
use voice_core::settings::Settings;
use voice_core::zh::ZhConverter;

fn read_wav(path: &str) -> anyhow::Result<Vec<u8>> {
    let mut r = hound::WavReader::open(path)?;
    let s = r.spec();
    anyhow::ensure!(
        s.channels == 1 && s.sample_rate == SAMPLE_RATE && s.bits_per_sample == 16,
        "需要 16kHz / mono / 16-bit WAV:ffmpeg -i 原檔 -ar 16000 -ac 1 -sample_fmt s16 輸出.wav"
    );
    Ok(r.samples::<i16>().flat_map(|x| x.unwrap_or(0).to_le_bytes()).collect())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let settings = Settings::load_or_migrate()?;
    let ids: Vec<_> = CATALOG.iter().map(|p| p.id).filter(|id| !settings.api_key(id).is_empty()).collect();
    println!("比較:{}(語言 {})\n", ids.join(", "), settings.language);
    for path in std::env::args().skip(1) {
        let pcm = match read_wav(&path) {
            Ok(p) => p,
            Err(e) => {
                println!("## {path}\n\n略過:{e}\n");
                continue;
            }
        };
        println!("## {path}({:.1} 秒)\n", pcm.len() as f64 / (SAMPLE_RATE as f64 * 2.0));
        let runs = ids.iter().map(|id| {
            let pcm = pcm.clone();
            let settings = settings.clone();
            async move {
                let provider = providers::build(&settings, id)?;
                let (tx, rx) = tokio::sync::mpsc::channel(64);
                let streaming = provider.streaming();
                // 串流 provider 以實際說話速度送音訊
                let feeder = tokio::spawn(async move {
                    for chunk in pcm.chunks(CHUNK_BYTES) {
                        tx.send(chunk.to_vec()).await.ok();
                        if streaming {
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    }
                    Instant::now()
                });
                let session = Session { newline_on_pause: settings.newline_on_pause, converter: ZhConverter::for_language(&settings.language) };
                let out = session.run(provider.as_ref(), rx, |_| {}).await;
                let audio_end = feeder.await?;
                anyhow::Ok((out, audio_end.elapsed()))
            }
        });
        for (id, res) in ids.iter().zip(futures_util::future::join_all(runs).await) {
            match res {
                Ok((out, waited)) => {
                    let text = out.text.replace('\n', " / ");
                    let err = out.error.map(|e| format!(" [錯誤 {e}]")).unwrap_or_default();
                    println!("- **{id}**(收尾 {:.1}s):{text}{err}", waited.as_secs_f64());
                }
                Err(e) => println!("- **{id}**:錯誤 {e:#}"),
            }
        }
        println!();
    }
    Ok(())
}
