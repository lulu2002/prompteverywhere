//! 語音輸入引擎:辨識服務、文字組裝、設定、紀錄。不碰 UI,也不碰作業系統。
//!
//! 錄音、快捷鍵、貼上、錄音時靜音其他 app 這些跟平台有關的事放在 app 那一層。

pub mod history;
pub mod legacy;
pub mod providers;
pub mod session;
pub mod settings;
pub mod sink;
pub mod zh;

/// 設定檔、資料夾、單一實例 socket 用的識別名稱。
pub const APP_ID: &str = "prompteverywhere";
pub const PRODUCT_NAME: &str = "PromptEverywhere";
pub const PRODUCT_NAME_ZH: &str = "隨地語音 Prompt";
