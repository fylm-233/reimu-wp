use lofty::{file::TaggedFileExt, probe::Probe};
use reimuplayer::music::lyrics::{parse_lrc, Lyrics};
use std::path::Path;

pub fn thumbnail_url(url: &str, pixels: u32) -> String {
    let secure = url.replacen("http://", "https://", 1);
    let host = secure
        .strip_prefix("https://")
        .unwrap_or_default()
        .split('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !(host.ends_with(".music.126.net") || host.ends_with(".music.163.com"))
        || secure.contains("param=")
    {
        return secure;
    }
    let (base, fragment) = secure.split_once('#').unwrap_or((&secure, ""));
    let separator = if base.contains('?') { '&' } else { '?' };
    let px = pixels.clamp(48, 768);
    format!(
        "{base}{separator}param={px}y{px}{}",
        if fragment.is_empty() {
            String::new()
        } else {
            format!("#{fragment}")
        }
    )
}

// Exact local associations only: embedded artwork, track sidecar, then folder artwork.
pub fn cover(path: &Path) -> Option<String> {
    if let Ok(file) = Probe::open(path).and_then(|p| p.read()) {
        for tag in file.tags() {
            for picture in tag.pictures() {
                if let Some(uri) = image_uri(picture.data()) {
                    return Some(uri);
                }
            }
        }
    }
    let parent = path.parent()?;
    let mut candidates = vec![path.with_extension("jpg"), path.with_extension("png")];
    for name in [
        "cover.jpg",
        "cover.png",
        "folder.jpg",
        "folder.png",
        "Cover.jpg",
        "Folder.jpg",
    ] {
        candidates.push(parent.join(name));
    }
    candidates.into_iter().find_map(|p| {
        if std::fs::metadata(&p).ok()?.len() > 12 * 1024 * 1024 {
            return None;
        }
        image_uri(&std::fs::read(p).ok()?)
    })
}
fn image_uri(bytes: &[u8]) -> Option<String> {
    crate::cover_cache::image_uri(bytes)
}
pub fn lyrics(path: &Path) -> Option<Lyrics> {
    let p = path.with_extension("lrc");
    if std::fs::metadata(&p).ok()?.len() > 2 * 1024 * 1024 {
        return None;
    }
    let text = std::fs::read_to_string(p).ok()?;
    let result = parse_lrc(text.trim_start_matches('\u{feff}'));
    (!result.is_empty()).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thumbnail_query_preserves_other_parameters_and_non_cdn_urls() {
        assert_eq!(
            thumbnail_url("http://p3.music.126.net/art.jpg", 384),
            "https://p3.music.126.net/art.jpg?param=384y384"
        );
        assert_eq!(
            thumbnail_url("https://p3.music.126.net/art.jpg?x=1#part", 96),
            "https://p3.music.126.net/art.jpg?x=1&param=96y96#part"
        );
        assert_eq!(
            thumbnail_url("https://other.example/art.jpg", 384),
            "https://other.example/art.jpg"
        );
        assert_eq!(
            thumbnail_url("https://p3.music.126.net/art.jpg?param=200y200", 384),
            "https://p3.music.126.net/art.jpg?param=200y200"
        );
    }
    #[test]
    fn sidecar_association_and_clock() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/asset-test");
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("song.wav");
        std::fs::write(
            song.with_extension("lrc"),
            "[00:01.00]first\n[00:03.00]second",
        )
        .unwrap();
        let parsed = lyrics(&song).unwrap();
        assert_eq!(parsed.line_at(std::time::Duration::from_secs(2)), Some(0));
        assert_eq!(parsed.line_at(std::time::Duration::from_secs(3)), Some(1));
        assert!(lyrics(&dir.join("other.wav")).is_none());
        assert!(image_uri(b"not an image").is_none());
    }
}
