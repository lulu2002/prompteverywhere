//! 最近的辨識紀錄,讓使用者從 tray / 設定介面再複製一次。

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    /// Unix 毫秒,同時當 id 用。
    pub at_ms: u64,
    pub text: String,
    pub provider: String,
    /// 這次講了多久。
    pub duration_ms: u64,
}

pub struct History {
    path: PathBuf,
    max_entries: usize,
    entries: Vec<Entry>,
}

impl History {
    pub fn default_path() -> PathBuf {
        crate::settings::data_dir().join("history.json")
    }

    /// 檔案壞掉就當作沒有紀錄,不要讓整個 app 起不來。
    pub fn open(path: &Path, max_entries: usize) -> Self {
        let entries = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let mut h = Self { path: path.to_owned(), max_entries, entries };
        h.truncate();
        h
    }

    /// 新的在前。
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn push(&mut self, text: &str, provider: &str, duration_ms: u64) -> Result<Entry> {
        let at_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let entry = Entry { at_ms, text: text.to_owned(), provider: provider.to_owned(), duration_ms };
        self.entries.insert(0, entry.clone());
        self.truncate();
        self.save()?;
        Ok(entry)
    }

    pub fn remove(&mut self, at_ms: u64) -> Result<()> {
        self.entries.retain(|e| e.at_ms != at_ms);
        self.save()
    }

    pub fn clear(&mut self) -> Result<()> {
        self.entries.clear();
        self.save()
    }

    pub fn set_max_entries(&mut self, max: usize) -> Result<()> {
        self.max_entries = max;
        self.truncate();
        self.save()
    }

    fn truncate(&mut self) {
        self.entries.truncate(self.max_entries);
    }

    fn save(&self) -> Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string(&self.entries)?)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_capped_and_persisted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.json");
        let mut h = History::open(&path, 2);
        for t in ["a", "b", "c"] {
            h.push(t, "soniox", 1000).unwrap();
        }
        let texts: Vec<_> = h.entries().iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["c", "b"]);
        assert_eq!(History::open(&path, 10).entries().len(), 2);
    }

    #[test]
    fn corrupt_file_is_empty_history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.json");
        std::fs::write(&path, "{not json").unwrap();
        assert!(History::open(&path, 10).entries().is_empty());
    }
}
