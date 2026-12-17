//! 一次語音輸入的完整流程:錄音 → 辨識 → 字幕 → 剪貼簿/貼上 → 紀錄。
//!
//! 狀態只有一份(`AppState::dictation`),快捷鍵、tray、popup 的 Enter/Esc 都透過這裡的
//! [`toggle`] / [`finish`] / [`cancel`] 操作。鎖只在很短的區段持有,不跨 await。

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{mpsc, oneshot};
use voice_core::providers;
use voice_core::session::Session;
use voice_core::zh::ZhConverter;
use voice_platform::focus::{FocusGuard, FocusOptions};

use crate::{AppState, audio, output, tray, windows};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// 快捷鍵啟動:popup、暫停媒體、貼上、紀錄
    Normal,
    /// 首次精靈的「試講」:只回報字幕,不碰剪貼簿
    Test,
}

pub struct Running {
    id: u64,
    mode: Mode,
    capture: Option<audio::Capture>,
    guard: Option<FocusGuard>,
    /// 最新的「已確定 + 進行中」文字,辨識服務沒回應時用它收尾
    latest: Arc<Mutex<String>>,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
    provider: String,
    streaming: bool,
    started: Instant,
    errored: bool,
    done: Option<oneshot::Sender<String>>,
}

#[derive(Clone, Serialize)]
struct StatePayload<'a> {
    kind: &'a str,
    message: &'a str,
}

#[derive(Clone, Serialize)]
struct TranscriptPayload {
    final_text: String,
    interim: String,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// 音量(0–100)低於這個值算沒在講話。實測安靜房間約 1,講話通常 30 以上。
const SILENT_LEVEL: u8 = 8;

/// 數連續幾塊(每塊 100ms)是靜音;剛好滿 `minutes` 分鐘時回 true,只回一次。0 分鐘 = 停用。
struct IdleDetector {
    silent: AtomicU32,
    limit: u32,
}

impl IdleDetector {
    fn new(minutes: u32) -> Self {
        Self { silent: AtomicU32::new(0), limit: minutes.saturating_mul(600) }
    }

    fn tick(&self, level: u8) -> bool {
        if self.limit == 0 || level >= SILENT_LEVEL {
            self.silent.store(0, Ordering::Relaxed);
            return false;
        }
        self.silent.fetch_add(1, Ordering::Relaxed) + 1 == self.limit
    }
}

fn emit_state(app: &AppHandle, kind: &str, message: &str) {
    let _ = app.emit("state", StatePayload { kind, message });
}

fn slot(app: &AppHandle) -> std::sync::MutexGuard<'_, Option<Running>> {
    app.state::<AppState>().inner().dictation.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn is_running(app: &AppHandle) -> bool {
    slot(app).is_some()
}

/// 快捷鍵與 tray:沒在聽就開始,在聽就結束。
pub fn toggle(app: &AppHandle) {
    applog!("toggle(聆聽中={})", is_running(app));
    if is_running(app) {
        finish(app);
    } else if let Err(e) = start(app, Mode::Normal, None) {
        notify(app, "無法開始語音輸入", &format!("{e:#}"));
        windows::open_settings(app, Some("provider"));
    }
}

pub fn start(app: &AppHandle, mode: Mode, done: Option<oneshot::Sender<String>>) -> anyhow::Result<()> {
    let settings = app.state::<AppState>().settings();
    let provider = providers::build(&settings, &settings.provider)?;
    applog!("開始 mode={mode:?} provider={}", provider.id());
    let (tx, rx) = mpsc::channel(256);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let level_app = app.clone();
    let idle_minutes = settings.idle_stop_minutes;
    let idle = IdleDetector::new(idle_minutes);
    let capture = audio::start(tx, move |lv| {
        let _ = level_app.emit("level", lv);
        if idle.tick(lv) {
            // 這裡在錄音 thread 上,finish 會 join 這條 thread,得換個地方呼叫
            let app = level_app.clone();
            tauri::async_runtime::spawn(async move {
                if slot(&app).as_ref().is_some_and(|r| r.id == id) {
                    applog!("連續 {idle_minutes} 分鐘沒聲音,自動結束");
                    notify(&app, "已自動結束語音輸入", &format!("連續 {idle_minutes} 分鐘沒有聲音"));
                    finish(&app);
                }
            });
        }
    })?;

    let latest = Arc::new(Mutex::new(String::new()));
    let guard = (mode == Mode::Normal).then(|| {
        FocusGuard::new(FocusOptions {
            pause_media: settings.focus.pause_media,
            mute_output: settings.focus.mute_output,
            mute_mic_apps: settings.focus.mute_mic_apps.iter().map(|a| a.to_lowercase()).collect(),
        })
    });
    *slot(app) = Some(Running {
        id,
        mode,
        capture: Some(capture),
        guard,
        latest: latest.clone(),
        task: None,
        provider: provider.id().to_owned(),
        streaming: provider.streaming(),
        started: Instant::now(),
        errored: false,
        done,
    });

    let _ = app.emit("transcript", TranscriptPayload { final_text: String::new(), interim: String::new() });
    emit_state(app, "listening", "");
    if mode == Mode::Normal {
        windows::show_popup(app);
        tray::set_recording(app, true);
        // 暫停媒體要跑好幾個外部指令,不要卡住 UI
        let app2 = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let taken = slot(&app2).as_mut().filter(|r| r.id == id).and_then(|r| r.guard.take());
            let Some(mut g) = taken else { return };
            g.engage();
            let mut s = slot(&app2);
            match s.as_mut().filter(|r| r.id == id) {
                Some(r) => r.guard = Some(g),
                // 暫停的同時使用者已經按了結束:馬上恢復
                None => {
                    drop(s);
                    g.release();
                }
            }
        });
    }

    let app2 = app.clone();
    let session = Session {
        newline_on_pause: settings.newline_on_pause,
        converter: settings.traditional_chinese.then(|| ZhConverter::for_language(&settings.language)).flatten(),
    };
    let task = tauri::async_runtime::spawn(async move {
        let outcome = session
            .run(provider.as_ref(), rx, |t| {
                let mut combined = t.final_text.clone();
                combined.push_str(&t.interim);
                *latest.lock().unwrap_or_else(|e| e.into_inner()) = combined;
                let _ = app2.emit("transcript", TranscriptPayload { final_text: t.final_text, interim: t.interim });
            })
            .await;
        applog!("辨識結束:{} 字,{}ms,錯誤={:?}", outcome.text.chars().count(), outcome.duration_ms, outcome.error);
        match outcome.error {
            Some(err) if outcome.text.is_empty() => fail(&app2, id, &err),
            _ => complete(&app2, id, outcome.text),
        }
    });
    if let Some(r) = slot(app).as_mut().filter(|r| r.id == id) {
        r.task = Some(task);
    }
    Ok(())
}

/// Enter 或再按一次快捷鍵:停止錄音,等辨識服務把剩下的字送完。
pub fn finish(app: &AppHandle) {
    let (id, streaming) = {
        let mut s = slot(app);
        let Some(r) = s.as_mut() else { return };
        if r.errored {
            drop(s);
            return cancel(app);
        }
        if r.capture.is_none() {
            return; // 已經在收尾
        }
        r.capture.take(); // drop → 音訊 channel 關閉 → provider 開始收尾
        (r.id, r.streaming)
    };
    applog!("結束錄音,等辨識服務收尾");
    emit_state(app, "finishing", "");
    // 保險:provider 沒回應也要能結束(錄完才辨識的服務要上傳整段,給比較久)
    let timeout = if streaming { Duration::from_secs(4) } else { Duration::from_secs(65) };
    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(timeout).await;
        if slot(&app2).as_ref().is_some_and(|r| r.id == id) {
            applog!("辨識服務 {}s 內沒收尾,用目前的文字結束", timeout.as_secs());
        }
        let text = slot(&app2).as_ref().filter(|r| r.id == id).map(|r| r.latest.lock().map(|t| t.clone()).unwrap_or_default());
        if let Some(text) = text {
            complete(&app2, id, text);
        }
    });
}

/// Esc:什麼都不輸出。
pub fn cancel(app: &AppHandle) {
    let Some(mut r) = slot(app).take() else { return };
    applog!("取消");
    if let Some(t) = r.task.take() {
        t.abort();
    }
    r.capture.take();
    cleanup(app, r, None);
}

fn fail(app: &AppHandle, id: u64, message: &str) {
    let mut s = slot(app);
    let Some(r) = s.as_mut().filter(|r| r.id == id) else { return };
    r.errored = true;
    r.capture.take();
    let mode = r.mode;
    if let Some(mut g) = r.guard.take() {
        tauri::async_runtime::spawn_blocking(move || g.release());
    }
    if let Some(done) = r.done.take() {
        let _ = done.send(String::new());
    }
    drop(s);
    emit_state(app, "error", message);
    tray::set_recording(app, false);
    if mode == Mode::Test {
        slot(app).take();
    }
}

fn complete(app: &AppHandle, id: u64, text: String) {
    let r = {
        let mut s = slot(app);
        if s.as_ref().is_none_or(|r| r.id != id) {
            return; // 已經被逾時或取消處理過
        }
        s.take().expect("checked")
    };
    if let Some(t) = &r.task {
        t.abort(); // 逾時收尾時 provider 可能還卡著
    }
    cleanup(app, r, Some(text));
}

fn cleanup(app: &AppHandle, mut r: Running, text: Option<String>) {
    tray::set_recording(app, false);
    let mode = r.mode;
    if mode == Mode::Normal {
        windows::hide_popup(app);
    }
    let guard = r.guard.take();
    let done = r.done.take();
    let app = app.clone();
    let duration_ms = r.started.elapsed().as_millis() as u64;
    let provider = r.provider.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(mut g) = guard {
            let _ = tauri::async_runtime::spawn_blocking(move || g.release()).await;
        }
        let text = text.unwrap_or_default();
        if let Some(done) = done {
            let _ = done.send(text.clone());
        }
        if mode == Mode::Test || text.is_empty() {
            return;
        }
        let settings = app.state::<AppState>().settings();
        // 等焦點回到原本的視窗再貼上
        tokio::time::sleep(Duration::from_millis(settings.paste.delay_ms as u64)).await;
        applog!("輸出 {} 字(自動貼上={})", text.chars().count(), settings.paste.auto_paste);
        if let Err(e) = output::copy(&text) {
            notify(&app, "複製到剪貼簿失敗", &format!("{e:#}"));
            return;
        }
        if settings.paste.auto_paste {
            if let Err(e) = output::paste(settings.paste.shortcut) {
                notify(&app, &format!("{e:#}"), "文字已複製到剪貼簿,請手動貼上");
            }
        }
        if settings.history.enabled {
            let st = app.state::<AppState>();
            let _ = st.history.lock().unwrap_or_else(|e| e.into_inner()).push(&text, &provider, duration_ms);
            let _ = app.emit("history_changed", ());
            tray::refresh(&app);
        }
    });
}

/// 系統通知;Linux 用 notify-send,其他平台之後換成通知外掛。
pub fn notify(_app: &AppHandle, title: &str, body: &str) {
    applog!("通知:{title}:{body}");
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("notify-send").args(["-a", "隨地語音 Prompt", title, body]).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_detector_fires_once_after_continuous_silence() {
        let d = IdleDetector::new(3);
        assert!((1..1800).all(|_| !d.tick(0)));
        assert!(d.tick(0));
        assert!(!d.tick(0), "只觸發一次");
    }

    #[test]
    fn idle_detector_resets_on_speech() {
        let d = IdleDetector::new(1);
        (1..600).for_each(|_| assert!(!d.tick(SILENT_LEVEL - 1)));
        assert!(!d.tick(SILENT_LEVEL));
        assert!((1..600).all(|_| !d.tick(0)));
        assert!(d.tick(0));
    }

    #[test]
    fn idle_detector_zero_minutes_never_fires() {
        let d = IdleDetector::new(0);
        assert!((0..100_000).all(|_| !d.tick(0)));
    }
}
