//! 只讀取,不改任何狀態:確認解析器吃得懂這台機器的真實輸出。
use voice_platform::focus::{parse_inspect, parse_mic_streams, parse_playing};

fn sh(cmd: &str, args: &[&str]) -> String {
    std::process::Command::new(cmd).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

fn main() {
    println!("default sink: {:?}", parse_inspect(&sh("wpctl", &["inspect", "@DEFAULT_AUDIO_SINK@"])));
    println!("playing: {:?}", parse_playing(&sh("playerctl", &["-a", "metadata", "--format", "{{playerInstance}}\t{{status}}"])));
    let apps: Vec<String> = ["legcord", "discord", "vesktop", "chrom", "firefox"].map(String::from).to_vec();
    println!("mic streams matching {apps:?}: {:?}", parse_mic_streams(&sh("pw-dump", &[]), &apps));
}
