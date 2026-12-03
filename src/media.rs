use std::path::Path;

pub const EXTENSIONS: [&str; 12] = [
    "mp4", "webm", "mkv", "mov", "avi", "m4v", "jpg", "jpeg", "png", "webp", "bmp", "gif",
];

pub fn is_media(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()))
}

pub fn is_video(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("mp4" | "webm" | "mkv" | "mov" | "avi" | "m4v" | "gif")
    )
}

#[cfg(test)]
mod tests {
    use super::{is_media, is_video};
    use std::path::Path;

    #[test]
    fn media_extensions_are_case_insensitive_and_include_supported_formats() {
        assert!(is_media(Path::new("fond.MP4")));
        assert!(is_media(Path::new("image.bmp")));
        assert!(!is_media(Path::new("notes.txt")));
        assert!(!is_media(Path::new("sans-extension")));
    }

    #[test]
    fn video_classification_includes_gif_but_not_still_images() {
        assert!(is_video(Path::new("animation.GIF")));
        assert!(!is_video(Path::new("image.png")));
    }
}
