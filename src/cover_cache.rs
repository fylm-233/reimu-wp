use md5::{Digest, Md5};
use std::{
    borrow::Cow,
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
};
pub fn root() -> PathBuf {
    crate::app_paths::data_dir().join("cover-cache")
}
pub fn image_uri(bytes: &[u8]) -> Option<String> {
    static ENCODER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _encoder = ENCODER.lock().ok()?;
    if bytes.len() > 12 * 1024 * 1024 {
        return None;
    }
    let key = format!("{:x}", Md5::digest(bytes));
    let file = root().join(format!("{key}.jpg"));
    if !file.exists() {
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let picture = reader.decode().ok()?.thumbnail(384, 384).to_rgb8();
        std::fs::create_dir_all(root()).ok()?;
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 78)
            .encode_image(&picture)
            .ok()?;
        let pending = file.with_extension("pending");
        std::fs::write(&pending, jpg).ok()?;
        std::fs::rename(pending, &file).ok()?;
    }
    #[cfg(any(target_os = "windows", target_os = "android"))]
    return Some(format!("http://reimucovers.localhost/{key}.jpg"));
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    Some(format!("reimucovers://localhost/{key}.jpg"))
}
fn cache_file(name: &str) -> Option<PathBuf> {
    let name = name.trim_start_matches('/');
    let stem = name.strip_suffix(".jpg")?;
    (stem.len() == 32 && stem.bytes().all(|c| c.is_ascii_hexdigit())).then(|| root().join(name))
}
pub fn valid_uri(uri: &str) -> bool {
    if uri.contains("reimucovers") {
        uri.rsplit('/')
            .next()
            .and_then(cache_file)
            .is_some_and(|p| p.is_file())
    } else {
        !uri.starts_with("data:")
    }
}
pub fn install(config: dioxus::desktop::Config) -> dioxus::desktop::Config {
    type Job = (String, dioxus::desktop::RequestAsyncResponder);
    let (tx, rx) = mpsc::channel::<Job>();
    let rx = Arc::new(Mutex::new(rx));
    for _ in 0..2 {
        let rx = rx.clone();
        std::thread::spawn(move || loop {
            let job = rx.lock().unwrap().recv();
            let Ok((path, responder)) = job else { break };
            let bytes = cache_file(&path).and_then(|p| std::fs::read(p).ok());
            let status = if bytes.is_some() { 200 } else { 404 };
            let response = dioxus::desktop::wry::http::Response::builder()
                .status(status)
                .header("Content-Type", "image/jpeg")
                .header("Cache-Control", "public, max-age=31536000, immutable")
                .header("Access-Control-Allow-Origin", "*")
                .body(Cow::Owned(bytes.unwrap_or_default()))
                .unwrap();
            responder.respond(response);
        });
    }
    config.with_asynchronous_custom_protocol("reimucovers", move |_, request, responder| {
        let _ = tx.send((request.uri().path().to_owned(), responder));
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_disk_thumbnail_deduplicates_and_rejects_path_escape() {
        let picture = image::RgbImage::from_pixel(1200, 800, image::Rgb([31, 93, 76]));
        let mut png = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let first = image_uri(png.get_ref()).unwrap();
        assert_eq!(image_uri(png.get_ref()).unwrap(), first);
        assert!(!first.starts_with("data:"));
        assert!(valid_uri(&first));
        let cached = cache_file(first.rsplit('/').next().unwrap()).unwrap();
        let small = image::open(cached).unwrap();
        assert_eq!((small.width(), small.height()), (384, 256));
        assert!(cache_file("../../secret.jpg").is_none());
        assert!(image_uri(b"invalid image").is_none());
    }
}
