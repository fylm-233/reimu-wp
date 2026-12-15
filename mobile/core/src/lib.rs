//! Shared mobile contracts; no desktop renderer, file picker, device audio or credentials.
#[path = "../../../src/play_order.rs"]
pub mod play_order;
// Preserve the existing parser verbatim; its legacy range syntax is not a mobile defect.
#[allow(clippy::manual_range_contains)]
#[path = "../../../vendor/reimu-core/src/music/lyrics.rs"]
pub mod lyrics;
use serde::{Deserialize, Serialize};
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Android,
    HarmonyNext,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct InitConfig {
    pub platform: Platform,
    pub files_dir: String,
    pub cache_dir: String,
}
impl InitConfig {
    pub fn validate(&self) -> Result<(), String> {
        if !self.files_dir.starts_with('/')
            || !self.cache_dir.starts_with('/')
            || self.files_dir.contains("..")
            || self.cache_dir.contains("..")
        {
            return Err("Host must supply absolute sandbox paths, without parent traversal".into());
        }
        Ok(())
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MediaSource {
    DocumentUri { uri: String },
    RemoteHttps { url: String },
}
impl MediaSource {
    pub fn validate(&self) -> bool {
        match self {
            Self::DocumentUri { uri } => {
                uri.starts_with("content://") || uri.starts_with("file://")
            }
            Self::RemoteHttps { url } => url.starts_with("https://"),
        }
    }
}
#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum Request {
    Capabilities,
    Initialize {
        config: InitConfig,
    },
    ParseLyrics {
        lrc: String,
    },
    ShufflePreview {
        count: usize,
        current: Option<usize>,
    },
}
pub fn dispatch(input: &str) -> Result<serde_json::Value, String> {
    let request: Request = serde_json::from_str(input).map_err(|e| e.to_string())?;
    match request {
        Request::Capabilities => Ok(
            serde_json::json!({"api_version":1,"shared_lyrics":true,"shared_shuffle":true,"native_playback":false,"secure_session_store":false,"netease_mobile":false}),
        ),
        Request::Initialize { config } => {
            config.validate()?;
            Ok(
                serde_json::json!({"api_version":1,"host_paths_valid":true,"platform":config.platform}),
            )
        }
        Request::ParseLyrics { lrc } => {
            if lrc.len() > 2 * 1024 * 1024 {
                return Err("Lyrics exceed 2 MiB".into());
            }
            let lyrics = lyrics::parse_lrc(&lrc);
            Ok(
                serde_json::json!({"line_count":lyrics.lines.len(),"lines":lyrics.lines.iter().map(|l|serde_json::json!({"start_ms":l.start_ms,"text":l.text})).collect::<Vec<_>>()}),
            )
        }
        Request::ShufflePreview { count, current } => {
            if count > 10000 {
                return Err("Preview exceeds 10000 tracks".into());
            }
            let mut order = play_order::RandomOrder::default();
            let mut at = current;
            let mut result = Vec::new();
            for _ in 0..count.saturating_sub(usize::from(current.is_some())) {
                at = order.step(at, count, false);
                if let Some(i) = at {
                    result.push(i);
                }
            }
            Ok(serde_json::json!({"indices":result}))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sandbox_and_uri_contracts() {
        assert!(InitConfig {
            platform: Platform::Android,
            files_dir: "/data/user/0/app/files".into(),
            cache_dir: "/data/user/0/app/cache".into()
        }
        .validate()
        .is_ok());
        assert!(InitConfig {
            platform: Platform::HarmonyNext,
            files_dir: "../files".into(),
            cache_dir: "/cache".into()
        }
        .validate()
        .is_err());
        assert!(MediaSource::DocumentUri {
            uri: "content://music/42".into()
        }
        .validate());
    }
    #[test]
    fn bridge_contract_and_limits() {
        assert_eq!(
            dispatch(r#"{"operation":"parse_lyrics","lrc":"[00:01.00]QA lyric"}"#).unwrap()
                ["line_count"],
            1
        );
        assert!(
            dispatch(r#"{"operation":"shuffle_preview","count":10001,"current":null}"#).is_err()
        );
        assert_eq!(
            dispatch(r#"{"operation":"capabilities"}"#).unwrap()["native_playback"],
            false
        );
    }
}
