//! 從預設麥克風錄音,轉成辨識服務要的 16kHz / mono / s16le,每 100ms 一塊。
//!
//! cpal 在三個平台各走 WASAPI / CoreAudio / ALSA(PipeWire)。裝置的取樣率、聲道數不一定,
//! 這裡負責混成單聲道再降頻。

use std::sync::mpsc as std_mpsc;
use std::thread::JoinHandle;

use anyhow::{Context, Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, SizedSample};
use tokio::sync::mpsc;
use voice_core::providers::{CHUNK_BYTES, SAMPLE_RATE};

/// 錄音中;drop 或呼叫 [`Capture::stop`] 就停,音訊 channel 隨之關閉。
pub struct Capture {
    stop: Option<std_mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

/// 除錯用:設了 PROMPTEVERYWHERE_DEBUG_AUDIO=1 時,把最後一次送給辨識服務的音訊存成 wav。
/// 預設關閉:使用者的聲音不該默默留在硬碟上。
static DEBUG_PCM: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());

fn debug_audio() -> bool {
    std::env::var_os("PROMPTEVERYWHERE_DEBUG_AUDIO").is_some()
}

impl Capture {
    pub fn stop(&mut self) {
        self.stop.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
            if debug_audio() {
                let pcm = std::mem::take(&mut *DEBUG_PCM.lock().unwrap_or_else(|e| e.into_inner()));
                let path = voice_core::settings::data_dir().join("last-recording.wav");
                let _ = std::fs::write(&path, voice_core::providers::pcm_to_wav(&pcm));
                crate::applog!("除錯:錄音存到 {}", path.display());
            }
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop();
    }
}

/// `on_level`:0–100 的音量,每塊呼叫一次。
pub fn start(tx: mpsc::Sender<Vec<u8>>, on_level: impl Fn(u8) + Send + 'static) -> Result<Capture> {
    let (stop_tx, stop_rx) = std_mpsc::channel::<()>();
    let (ready_tx, ready_rx) = std_mpsc::channel::<Result<()>>();

    // cpal 的 stream 在部分平台不能跨 thread,整段生命週期留在同一條 thread
    let thread = std::thread::Builder::new().name("audio-capture".into()).spawn(move || {
        let stream = match open_stream(tx, on_level) {
            Ok(s) => s,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };
        let _ = ready_tx.send(Ok(()));
        // 等到 stop sender 被 drop
        let _ = stop_rx.recv();
        drop(stream);
    })?;

    ready_rx.recv().map_err(|_| anyhow!("錄音 thread 意外結束"))??;
    Ok(Capture { stop: Some(stop_tx), thread: Some(thread) })
}

fn open_stream(tx: mpsc::Sender<Vec<u8>>, on_level: impl Fn(u8) + Send + 'static) -> Result<cpal::Stream> {
    let host = cpal::default_host();
    let device = host.default_input_device().context("找不到麥克風")?;
    let config = device.default_input_config().context("讀不到麥克風的格式")?;
    let channels = config.channels() as usize;
    let rate = config.sample_rate().0;
    let format = config.sample_format();
    let stream_config: cpal::StreamConfig = config.into();
    crate::applog!(
        "麥克風:{} {}Hz {}ch {:?}",
        device.name().unwrap_or_else(|_| "?".into()),
        rate,
        channels,
        format
    );

    let mut conv = Converter::new(rate, channels, tx, on_level);
    let err = |e| eprintln!("錄音錯誤:{e}");
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, &stream_config, move |d| conv.push(d), err)?,
        SampleFormat::I16 => build::<i16>(&device, &stream_config, move |d| conv.push(d), err)?,
        SampleFormat::U16 => build::<u16>(&device, &stream_config, move |d| conv.push(d), err)?,
        SampleFormat::I32 => build::<i32>(&device, &stream_config, move |d| conv.push(d), err)?,
        other => return Err(anyhow!("不支援的麥克風格式:{other:?}")),
    };
    stream.play().context("麥克風無法開始錄音")?;
    Ok(stream)
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut on_data: impl FnMut(&[f32]) + Send + 'static,
    on_err: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<cpal::Stream>
where
    T: SizedSample + Send + 'static,
    f32: cpal::FromSample<T>,
{
    let mut buf = Vec::new();
    let stream = device.build_input_stream(
        config,
        move |data: &[T], _| {
            buf.clear();
            buf.extend(data.iter().map(|s| <f32 as cpal::FromSample<T>>::from_sample_(*s)));
            on_data(&buf);
        },
        on_err,
        None,
    )?;
    Ok(stream)
}

/// 多聲道 → 單聲道,任意取樣率 → 16kHz(區間平均,語音夠用),湊滿 100ms 才送出。
struct Converter<L> {
    channels: usize,
    ratio: f64,
    acc: f64,
    sum: f32,
    n: u32,
    out: Vec<u8>,
    tx: mpsc::Sender<Vec<u8>>,
    on_level: L,
    chunks: u64,
    max_peak: u16,
}

impl<L: Fn(u8)> Converter<L> {
    fn new(rate: u32, channels: usize, tx: mpsc::Sender<Vec<u8>>, on_level: L) -> Self {
        Self {
            channels: channels.max(1),
            ratio: rate as f64 / SAMPLE_RATE as f64,
            acc: 0.0,
            sum: 0.0,
            n: 0,
            out: Vec::with_capacity(CHUNK_BYTES),
            tx,
            on_level,
            chunks: 0,
            max_peak: 0,
        }
    }

    fn push(&mut self, interleaved: &[f32]) {
        for frame in interleaved.chunks(self.channels) {
            let mono = frame.iter().sum::<f32>() / frame.len() as f32;
            self.sum += mono;
            self.n += 1;
            self.acc += 1.0;
            if self.acc >= self.ratio {
                let s = (self.sum / self.n as f32).clamp(-1.0, 1.0);
                self.out.extend_from_slice(&((s * i16::MAX as f32) as i16).to_le_bytes());
                self.acc -= self.ratio;
                self.sum = 0.0;
                self.n = 0;
                if self.out.len() >= CHUNK_BYTES {
                    self.flush();
                }
            }
        }
    }

    fn flush(&mut self) {
        let chunk = std::mem::replace(&mut self.out, Vec::with_capacity(CHUNK_BYTES));
        let peak = chunk.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap_or(0);
        self.chunks += 1;
        self.max_peak = self.max_peak.max(peak);
        if self.chunks % 10 == 0 {
            crate::applog!("錄音 {:.1}s,這一秒最大音量 {}", self.chunks as f32 / 10.0, self.max_peak);
            self.max_peak = 0;
        }
        (self.on_level)((peak as u32 * 100 / 12_000).min(100) as u8);
        if debug_audio() {
            DEBUG_PCM.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(&chunk);
        }
        // 辨識服務卡住時寧可丟掉音訊,也不能卡住音訊 callback
        if self.tx.try_send(chunk).is_err() && !self.tx.is_closed() {
            crate::applog!("音訊佇列滿了,丟掉 100ms");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmixes_and_resamples_48k_stereo_to_16k_mono() {
        let (tx, mut rx) = mpsc::channel(16);
        let mut c = Converter::new(48_000, 2, tx, |_| {});
        // 100ms @ 48kHz stereo,左右聲道都是 0.5
        c.push(&vec![0.5f32; 4_800 * 2]);
        let chunk = rx.try_recv().expect("一塊 100ms");
        assert_eq!(chunk.len(), CHUNK_BYTES);
        let first = i16::from_le_bytes([chunk[0], chunk[1]]);
        assert!((first - i16::MAX / 2).abs() <= 1);
    }
}
