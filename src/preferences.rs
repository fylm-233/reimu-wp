use reimuplayer::music::lyrics::Lyrics;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub close_action: CloseAction,
    pub lyric_mode: usize,
    pub volume: f32,
    pub repeat: u8,
    pub accent: usize,
    pub reduced: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            close_action: CloseAction::Ask,
            lyric_mode: 1,
            volume: 0.55,
            repeat: 0,
            accent: 0,
            reduced: false,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum CloseAction {
    #[default]
    Ask,
    Tray,
    Exit,
}
impl CloseAction {
    pub fn value(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Tray => "tray",
            Self::Exit => "exit",
        }
    }
}
fn path() -> std::path::PathBuf {
    crate::library_store::location().with_extension("settings.json")
}
pub fn load() -> Preferences {
    let mut prefs = std::fs::read(path())
        .ok()
        .and_then(|b| serde_json::from_slice::<Preferences>(&b).ok())
        .unwrap_or_default();
    prefs.lyric_mode = prefs.lyric_mode.min(2);
    prefs.volume = prefs.volume.clamp(0.0, 1.0);
    prefs.repeat = prefs.repeat.min(3);
    prefs.accent = prefs.accent.min(2);
    prefs
}
pub fn save(prefs: &Preferences) -> std::io::Result<()> {
    write_json(&path(), prefs)
}
pub fn write_json(path: &std::path::Path, value: &impl Serialize) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let pending = path.with_extension(format!("{}.pending", std::process::id()));
    let result = std::fs::write(&pending, bytes).and_then(|_| std::fs::rename(&pending, path));
    if result.is_err() {
        let _ = std::fs::remove_file(pending);
    }
    result
}
pub fn words(lyrics: &Lyrics, index: usize, mode: usize) -> (String, Option<String>) {
    let original = lyrics
        .lines
        .get(index)
        .map(|l| l.text.clone())
        .unwrap_or_default();
    let translation = lyrics.translation_for(index).filter(|s| *s != original);
    match (mode, translation) {
        (1, Some(t)) => (original, Some(t.to_owned())),
        (2, Some(t)) => (t.to_owned(), None),
        _ => (original, None),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use reimuplayer::music::lyrics::parse_lrc;
    #[test]
    fn old_settings_keep_lyric_mode_and_get_defaults() {
        let p: Preferences = serde_json::from_str(r#"{"lyric_mode":2}"#).unwrap();
        assert_eq!(p.lyric_mode, 2);
        assert_eq!(p.volume, 0.55);
        assert_eq!(p.close_action, CloseAction::Ask);
        let updated = Preferences {
            close_action: CloseAction::Tray,
            volume: 0.12,
            repeat: 3,
            accent: 2,
            reduced: true,
            ..p
        };
        assert!(
            serde_json::from_slice::<Preferences>(&serde_json::to_vec(&updated).unwrap()).unwrap()
                == updated
        );
    }
    #[test]
    fn display_modes_match_translation_by_timestamp_and_fallback() {
        let mut l = parse_lrc(
            "[00:01.00]QA English
[00:05.00]QA missing translation",
        );
        l.translation = parse_lrc("[00:01.00]QA 中文").lines;
        assert_eq!(words(&l, 0, 0), ("QA English".into(), None));
        assert_eq!(
            words(&l, 0, 1),
            ("QA English".into(), Some("QA 中文".into()))
        );
        assert_eq!(words(&l, 0, 2), ("QA 中文".into(), None));
        assert_eq!(words(&l, 1, 2), ("QA missing translation".into(), None));
    }
}
