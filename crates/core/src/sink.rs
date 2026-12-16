//! 把 provider 吐出來的片段組成最終文字。
//!
//! provider 不直接碰 UI:它只送 [`Event`],由 [`TextSink`] 決定怎麼斷行、怎麼顯示。

/// provider 回報的辨識事件。
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// `final_text`:新確定的文字(可為空);`interim`:目前進行中、還可能變動的文字。
    Update { final_text: String, interim: String },
    /// provider 判定一句話結束(停頓)。
    Pause,
}

impl Event {
    pub fn update(final_text: impl Into<String>, interim: impl Into<String>) -> Self {
        Event::Update { final_text: final_text.into(), interim: interim.into() }
    }
}

/// 累積辨識結果:`lines` 是因停頓斷開的句子,`finals` 是目前這行已確定的片段。
#[derive(Debug, Default, Clone)]
pub struct TextSink {
    joiner: String,
    newline_on_pause: bool,
    lines: Vec<String>,
    finals: Vec<String>,
    interim: String,
}

impl TextSink {
    pub fn new(joiner: &str, newline_on_pause: bool) -> Self {
        Self { joiner: joiner.to_owned(), newline_on_pause, ..Default::default() }
    }

    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Update { final_text, interim } => {
                if !final_text.is_empty() {
                    self.finals.push(final_text);
                }
                self.interim = interim;
            }
            Event::Pause => {
                if self.newline_on_pause && !self.finals.is_empty() {
                    let line = self.finals.join(&self.joiner).trim().to_owned();
                    self.lines.push(line);
                    self.finals.clear();
                }
            }
        }
    }

    /// 已確定的文字(不含進行中)。
    pub fn final_text(&self) -> String {
        let mut parts = self.lines.clone();
        if !self.finals.is_empty() {
            parts.push(self.finals.join(&self.joiner).trim().to_owned());
        }
        parts.join("\n")
    }

    pub fn interim(&self) -> &str {
        &self.interim
    }

    /// 已確定 + 進行中:錄音被提早收掉時,用這個當結果,不要讓使用者整段白講。
    pub fn combined(&self) -> String {
        let mut cur: Vec<&str> = self.finals.iter().map(String::as_str).filter(|s| !s.is_empty()).collect();
        if !self.interim.is_empty() {
            cur.push(&self.interim);
        }
        let mut lines = self.lines.clone();
        if !cur.is_empty() {
            lines.push(cur.join(&self.joiner).trim().to_owned());
        }
        lines.join("\n").trim().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_breaks_lines_and_interim_is_kept_separately() {
        let mut s = TextSink::new("", true);
        s.apply(Event::update("你好", "世"));
        assert_eq!(s.combined(), "你好世");
        s.apply(Event::update("世界", ""));
        s.apply(Event::Pause);
        s.apply(Event::update("", "第二"));
        assert_eq!(s.final_text(), "你好世界");
        assert_eq!(s.combined(), "你好世界\n第二");
    }

    #[test]
    fn pause_ignored_when_disabled() {
        let mut s = TextSink::new(" ", false);
        s.apply(Event::update("hello", ""));
        s.apply(Event::Pause);
        s.apply(Event::update("world", ""));
        assert_eq!(s.final_text(), "hello world");
    }
}
