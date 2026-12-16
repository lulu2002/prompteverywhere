// Windows release 版不要跳出主控台視窗
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod applog;
mod audio;
mod commands;
mod dictation;
mod hotkey;
mod kde;
mod output;
mod tray;
mod windows;

use std::sync::Mutex;

use tauri::{AppHandle, Manager, RunEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_global_shortcut::ShortcutState;
use voice_core::history::History;
use voice_core::settings::Settings;
use voice_platform::focus::FocusGuard;

pub struct AppState {
    settings: Mutex<Settings>,
    pub history: Mutex<History>,
    pub dictation: Mutex<Option<dictation::Running>>,
}

impl AppState {
    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// 存檔並套用需要立即生效的變更(開機啟動、紀錄上限、tray、聆聽視窗外觀)。
    pub fn save_settings(&self, app: &AppHandle, new: Settings) {
        let old = std::mem::replace(&mut *self.settings.lock().unwrap_or_else(|e| e.into_inner()), new.clone());
        if let Err(e) = new.save() {
            dictation::notify(app, "設定存檔失敗", &format!("{e:#}"));
        }
        if old.launch_at_login != new.launch_at_login {
            let al = app.autolaunch();
            let _ = if new.launch_at_login { al.enable() } else { al.disable() };
        }
        if old.history.max_entries != new.history.max_entries {
            let _ = self.history.lock().unwrap_or_else(|e| e.into_inner()).set_max_entries(new.history.max_entries);
        }
        commands::broadcast_settings(app, &new);
        tray::refresh(app);
    }
}

fn main() {
    // WebKitGTK 的 DMABUF 渲染在 NVIDIA + Wayland 上會直接讓程式崩潰(Protocol error 71)。
    // 介面很小,關掉沒有感覺得到的效能差異。必須在任何 thread 開始前設定
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY:此時還沒有其他 thread
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }

    applog::init();
    applog!("啟動 {} args={:?}", env!("CARGO_PKG_VERSION"), std::env::args().skip(1).collect::<Vec<_>>());
    let settings = Settings::load_or_migrate().unwrap_or_else(|e| {
        eprintln!("讀取設定失敗,使用預設值:{e:#}");
        Settings::default()
    });
    let history = History::open(&History::default_path(), settings.history.max_entries);
    // 上一次被砍掉沒來得及恢復的音樂/麥克風,先恢復
    FocusGuard::recover();

    let app = tauri::Builder::default()
        // 第二次啟動(KDE 快捷鍵會執行 `prompteverywhere --toggle`)轉交給常駐中的這一個
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            applog!("收到第二次啟動 argv={:?}", argv);
            if argv.iter().any(|a| a == "--toggle") {
                dictation::toggle(app);
            } else {
                windows::open_settings(app, None);
            }
        }))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--background"])))
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        dictation::toggle(app);
                    }
                })
                .build(),
        )
        .manage(AppState { settings: Mutex::new(settings), history: Mutex::new(history), dictation: Mutex::new(None) })
        .invoke_handler(tauri::generate_handler![
            commands::platform_info,
            commands::catalog,
            commands::get_settings,
            commands::save_settings,
            commands::verify_provider,
            commands::set_hotkey,
            commands::history_list,
            commands::history_copy,
            commands::history_delete,
            commands::history_clear,
            commands::open_url,
            commands::download_local_model,
            commands::start_test_dictation,
            commands::stop_test_dictation,
            commands::finish_onboarding,
            commands::finish_dictation,
            commands::cancel_dictation,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            tray::create(&handle)?;
            windows::create_popup(&handle)?;
            let s = handle.state::<AppState>().settings();

            // 開機啟動:第一次執行時照設定值註冊
            let al = handle.autolaunch();
            if s.launch_at_login && !al.is_enabled().unwrap_or(false) {
                let _ = al.enable();
            }
            if s.onboarding_completed {
                if let Err(e) = hotkey::on_startup(&handle, &s.hotkey) {
                    dictation::notify(&handle, "快捷鍵註冊失敗", &format!("{e:#}"));
                }
            } else {
                windows::open_onboarding(&handle);
            }
            // 程式沒在跑時按了快捷鍵:啟動後直接開始聆聽
            if std::env::args().any(|a| a == "--toggle") && s.onboarding_completed {
                dictation::toggle(&handle);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("啟動失敗");

    app.run(|_app, event| {
        // 關掉所有視窗不代表結束:常駐在系統匣
        if let RunEvent::ExitRequested { api, code: None, .. } = event {
            api.prevent_exit();
        }
    });
}
