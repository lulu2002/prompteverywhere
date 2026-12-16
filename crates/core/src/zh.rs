//! 把辨識結果轉成當地繁體用語(有些模型只吐簡體)。純 Rust,不再依賴系統的 opencc 指令。

use ferrous_opencc::OpenCC;
use ferrous_opencc::config::BuiltinConfig;

pub struct ZhConverter {
    to_local: OpenCC,
    to_simplified: OpenCC,
}

impl ZhConverter {
    /// `language` 是 BCP-47;只有 zh-TW / zh-HK 需要轉換,其他回傳 `None`。
    pub fn for_language(language: &str) -> Option<Self> {
        let table = match language.trim().to_ascii_lowercase().as_str() {
            "zh-tw" => BuiltinConfig::S2twp,
            "zh-hk" => BuiltinConfig::S2hk,
            _ => return None,
        };
        Some(Self {
            to_local: OpenCC::from_config(table).ok()?,
            to_simplified: OpenCC::from_config(BuiltinConfig::T2s).ok()?,
        })
    }

    pub fn convert(&self, text: &str) -> String {
        // 已經是繁體就不要再轉:s2twp 會把繁體的「干擾」改成「幹擾」、「實例」改成「例項」。
        // 含有繁體專用字(轉簡體會改動)就視為繁體
        if text.is_empty() || self.to_simplified.convert(text) != text {
            return text.to_owned();
        }
        // OpenCC 一律用「臺」,台灣日常寫法是「台」
        self.to_local.convert(text).replace('臺', "台")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_simplified_to_taiwan_vocabulary() {
        let c = ZhConverter::for_language("zh-TW").unwrap();
        assert_eq!(c.convert("这个软件的内存"), "這個軟體的記憶體");
        assert_eq!(c.convert("台湾"), "台灣");
    }

    #[test]
    fn leaves_traditional_text_alone() {
        let c = ZhConverter::for_language("zh-TW").unwrap();
        assert_eq!(c.convert("干擾這個實例"), "干擾這個實例");
    }

    #[test]
    fn no_converter_for_other_languages() {
        assert!(ZhConverter::for_language("en").is_none());
    }
}
