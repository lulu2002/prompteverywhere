//! 錄音期間暫停媒體、靜音輸出裝置與其他 app(例如 Discord)的麥克風,結束後只恢復自己動過的東西。
//!
//! 狀態寫在檔案裡:程式若被砍掉沒機會恢復,下次啟動時由 [`FocusGuard::recover`] 補做。
//! Linux 透過 playerctl / wpctl / pw-dump;其他平台之後補上,目前不做任何事。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default)]
pub struct FocusOptions {
    pub pause_media: bool,
    pub mute_output: bool,
    /// 程式名稱(小寫,部分比對)。
    pub mute_mic_apps: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub players: Vec<String>,
    pub streams: Vec<u32>,
    pub apps: Vec<String>,
    /// (node id, node.name):恢復時名稱對得上才解除靜音。
    pub sink: Option<(u32, String)>,
}

impl State {
    fn is_empty(&self) -> bool {
        self.players.is_empty() && self.streams.is_empty() && self.sink.is_none()
    }
}

/// 外部指令的執行結果;指令不存在時是 `None`(缺某個工具不應讓整個流程中斷)。
pub struct Output {
    pub ok: bool,
    pub stdout: String,
}

pub trait Runner {
    fn run(&self, cmd: &str, args: &[&str]) -> Option<Output>;
}

pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&self, cmd: &str, args: &[&str]) -> Option<Output> {
        let out = std::process::Command::new(cmd).args(args).output().ok()?;
        Some(Output { ok: out.status.success(), stdout: String::from_utf8_lossy(&out.stdout).into_owned() })
    }
}

pub fn default_state_path() -> PathBuf {
    directories::BaseDirs::new()
        .and_then(|d| d.runtime_dir().map(Path::to_path_buf))
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("{}-focus.json", voice_app_id()))
}

fn voice_app_id() -> &'static str {
    "prompteverywhere"
}

pub struct FocusGuard<R: Runner = SystemRunner> {
    opts: FocusOptions,
    runner: R,
    state_path: PathBuf,
    state: Option<State>,
}

impl FocusGuard<SystemRunner> {
    pub fn new(opts: FocusOptions) -> Self {
        Self::with_runner(opts, SystemRunner, default_state_path())
    }

    /// 上一次被砍掉沒來得及恢復的音樂/麥克風,先恢復。
    pub fn recover() {
        recover_with(&SystemRunner, &default_state_path());
    }
}

impl<R: Runner> FocusGuard<R> {
    pub fn with_runner(opts: FocusOptions, runner: R, state_path: PathBuf) -> Self {
        Self { opts, runner, state_path, state: None }
    }

    pub fn engage(&mut self) {
        if !cfg!(target_os = "linux") {
            return;
        }
        let r = &self.runner;
        let mut state = State { apps: self.opts.mute_mic_apps.clone(), ..Default::default() };
        if self.opts.pause_media {
            for player in playing_players(r) {
                r.run("playerctl", &["-p", &player, "pause"]);
                state.players.push(player);
            }
        }
        if self.opts.mute_output {
            // 靜音整個輸出裝置而不是逐條串流:錄音中途才開始播的聲音(通知、Discord 有人講話)也擋得住
            if let Some((id, name)) = sink_info(r, "@DEFAULT_AUDIO_SINK@") {
                if !is_muted(r, id) {
                    r.run("wpctl", &["set-mute", &id.to_string(), "1"]);
                    state.sink = Some((id, name));
                }
            }
        }
        if !self.opts.mute_mic_apps.is_empty() {
            for id in mic_streams(r, &self.opts.mute_mic_apps) {
                if !is_muted(r, id) {
                    r.run("wpctl", &["set-mute", &id.to_string(), "1"]);
                    state.streams.push(id);
                }
            }
        }
        if !state.is_empty() {
            if let Ok(json) = serde_json::to_string(&state) {
                let _ = std::fs::write(&self.state_path, json);
            }
        }
        self.state = Some(state);
    }

    pub fn release(&mut self) {
        if let Some(state) = self.state.take() {
            restore(&self.runner, &state);
        }
        let _ = std::fs::remove_file(&self.state_path);
    }
}

impl<R: Runner> Drop for FocusGuard<R> {
    /// 任何離開路徑(取消、錯誤、panic)都要恢復。
    fn drop(&mut self) {
        if self.state.is_some() {
            self.release();
        }
    }
}

pub fn recover_with(r: &impl Runner, state_path: &Path) {
    let Ok(text) = std::fs::read_to_string(state_path) else { return };
    if let Ok(state) = serde_json::from_str::<State>(&text) {
        restore(r, &state);
    }
    let _ = std::fs::remove_file(state_path);
}

fn restore(r: &impl Runner, state: &State) {
    if let Some((id, name)) = &state.sink {
        // 錄音中途換了耳機,或 node id 被回收給別的裝置:名稱對得上才解除
        if sink_info(r, &id.to_string()).is_some_and(|(_, n)| &n == name) {
            r.run("wpctl", &["set-mute", &id.to_string(), "0"]);
        }
    }
    for player in &state.players {
        // 使用者在錄音期間自己換成 Stopped 或關掉播放器就不要亂播
        if r.run("playerctl", &["-p", player, "status"]).is_some_and(|o| o.stdout.trim() == "Paused") {
            r.run("playerctl", &["-p", player, "play"]);
        }
    }
    if !state.streams.is_empty() {
        // node id 可能已被回收給別的串流,只解除仍然符合的
        let alive = mic_streams(r, &state.apps);
        for id in state.streams.iter().filter(|id| alive.contains(id)) {
            r.run("wpctl", &["set-mute", &id.to_string(), "0"]);
        }
    }
}

/* ---------------------------------------------------------------- 查詢與解析 */

fn ok_stdout(r: &impl Runner, cmd: &str, args: &[&str]) -> Option<String> {
    r.run(cmd, args).filter(|o| o.ok).map(|o| o.stdout)
}

fn playing_players(r: &impl Runner) -> Vec<String> {
    ok_stdout(r, "playerctl", &["-a", "metadata", "--format", "{{playerInstance}}\t{{status}}"])
        .map(|s| parse_playing(&s))
        .unwrap_or_default()
}

pub fn parse_playing(stdout: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        if let Some((player, "Playing")) = line.split_once('\t') {
            if !out.iter().any(|p| p == player) {
                out.push(player.to_owned());
            }
        }
    }
    out
}

fn is_muted(r: &impl Runner, id: u32) -> bool {
    // 查不到就當作已靜音:不去動不確定的東西
    ok_stdout(r, "wpctl", &["get-volume", &id.to_string()]).is_none_or(|s| s.contains("[MUTED]"))
}

fn sink_info(r: &impl Runner, target: &str) -> Option<(u32, String)> {
    parse_inspect(&ok_stdout(r, "wpctl", &["inspect", target])?)
}

/// `wpctl inspect` 輸出的 (node id, node.name)。
pub fn parse_inspect(stdout: &str) -> Option<(u32, String)> {
    let id = stdout.trim_start().strip_prefix("id ")?.split(',').next()?.trim().parse().ok()?;
    let name = stdout.lines().find_map(|l| {
        let l = l.trim_start_matches(|c: char| c.is_whitespace() || c == '*');
        let v = l.strip_prefix("node.name = \"")?;
        Some(v.strip_suffix('"')?.to_owned())
    })?;
    Some((id, name))
}

fn mic_streams(r: &impl Runner, apps: &[String]) -> Vec<u32> {
    ok_stdout(r, "pw-dump", &[]).map(|s| parse_mic_streams(&s, apps)).unwrap_or_default()
}

/// 找出程式名稱符合 apps 的麥克風錄音串流(PipeWire node id)。
pub fn parse_mic_streams(pw_dump: &str, apps: &[String]) -> Vec<u32> {
    let Ok(serde_json::Value::Array(objects)) = serde_json::from_str(pw_dump) else { return Vec::new() };
    objects
        .iter()
        .filter_map(|obj| {
            let props = &obj["info"]["props"];
            if props["media.class"] != "Stream/Input/Audio" {
                return None;
            }
            // Electron 系的 Discord client 的 application.name 常是 "Chromium",要靠執行檔名稱分辨
            let names = ["application.process.binary", "application.name", "node.name"]
                .iter()
                .filter_map(|k| props[*k].as_str())
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            apps.iter().any(|a| names.contains(a.as_str())).then(|| obj["id"].as_u64()).flatten().map(|id| id as u32)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;

    const INSPECT: &str = "id 57, type PipeWire:Interface:Node\n    alsa.card = \"1\"\n  * node.name = \"alsa_output.usb-headset\"\n    node.nick = \"Headset\"\n";
    const PW_DUMP: &str = r#"[
      {"id": 90, "info": {"props": {"media.class": "Stream/Input/Audio", "application.name": "Chromium", "application.process.binary": "legcord"}}},
      {"id": 91, "info": {"props": {"media.class": "Stream/Input/Audio", "application.name": "OBS"}}},
      {"id": 92, "info": {"props": {"media.class": "Stream/Output/Audio", "application.process.binary": "discord"}}}
    ]"#;

    #[test]
    fn parsers() {
        assert_eq!(parse_playing("spotify\tPlaying\nfirefox.instance1\tPaused\n"), ["spotify"]);
        assert_eq!(parse_inspect(INSPECT), Some((57, "alsa_output.usb-headset".into())));
        assert_eq!(parse_mic_streams(PW_DUMP, &["legcord".into(), "discord".into()]), [90]);
        assert!(parse_mic_streams("not json", &["x".into()]).is_empty());
    }

    /// 假的系統:記錄所有呼叫,依指令回傳固定輸出。
    #[derive(Default)]
    struct Fake {
        replies: HashMap<String, String>,
        calls: RefCell<Vec<String>>,
    }

    impl Runner for Fake {
        fn run(&self, cmd: &str, args: &[&str]) -> Option<Output> {
            let line = format!("{cmd} {}", args.join(" "));
            self.calls.borrow_mut().push(line.clone());
            // 最長的前綴優先,"playerctl -p spotify status" 才不會被 "playerctl -p spotify" 吃掉
            let stdout = self.replies.iter().filter(|(k, _)| line.starts_with(k.as_str())).max_by_key(|(k, _)| k.len()).map(|(_, v)| v.clone())?;
            Some(Output { ok: true, stdout })
        }
    }

    fn fake() -> Fake {
        let mut f = Fake::default();
        for (k, v) in [
            ("playerctl -a metadata", "spotify\tPlaying\n"),
            ("playerctl -p spotify status", "Paused\n"),
            ("playerctl -p spotify", ""),
            ("wpctl inspect", INSPECT),
            ("wpctl get-volume", "Volume: 0.40\n"),
            ("wpctl set-mute", ""),
            ("pw-dump", PW_DUMP),
        ] {
            f.replies.insert(k.into(), v.into());
        }
        f
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn engage_then_release_restores_only_what_it_changed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("focus.json");
        let opts = FocusOptions { pause_media: true, mute_output: true, mute_mic_apps: vec!["legcord".into()] };
        let mut g = FocusGuard::with_runner(opts, fake(), path.clone());
        g.engage();
        assert!(path.exists(), "狀態要先寫檔,被砍掉才能補救");
        let calls = g.runner.calls.borrow().clone();
        assert!(calls.contains(&"playerctl -p spotify pause".into()));
        assert!(calls.contains(&"wpctl set-mute 57 1".into()));
        assert!(calls.contains(&"wpctl set-mute 90 1".into()));
        assert!(!calls.iter().any(|c| c == "wpctl set-mute 91 1"), "沒列在清單的 app 不能動");

        g.runner.calls.borrow_mut().clear();
        g.release();
        let calls = g.runner.calls.borrow().clone();
        assert!(calls.contains(&"wpctl set-mute 57 0".into()));
        assert!(calls.contains(&"playerctl -p spotify play".into()));
        assert!(calls.contains(&"wpctl set-mute 90 0".into()));
        assert!(!path.exists());
    }

    #[test]
    fn recover_replays_saved_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("focus.json");
        let state = State { players: vec!["spotify".into()], streams: vec![], apps: vec![], sink: Some((57, "alsa_output.usb-headset".into())) };
        std::fs::write(&path, serde_json::to_string(&state).unwrap()).unwrap();
        let f = fake();
        recover_with(&f, &path);
        let calls = f.calls.borrow();
        assert!(calls.contains(&"wpctl set-mute 57 0".into()));
        assert!(calls.contains(&"playerctl -p spotify play".into()));
        assert!(!path.exists());
    }

    #[test]
    fn swapped_headset_is_not_unmuted() {
        let mut f = fake();
        f.replies.insert("wpctl inspect".into(), INSPECT.replace("usb-headset", "hdmi"));
        let state = State { sink: Some((57, "alsa_output.usb-headset".into())), ..Default::default() };
        restore(&f, &state);
        assert!(!f.calls.borrow().iter().any(|c| c == "wpctl set-mute 57 0"));
    }
}
