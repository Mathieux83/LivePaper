use crate::config::Config;
use crate::media;
use image::{DynamicImage, ImageFormat};
use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

const THUMBNAIL_WIDTH: u32 = 256;
const THUMBNAIL_HEIGHT: u32 = 144;
const VIDEO_FRAME_TIMEOUT: Duration = Duration::from_secs(8);
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub struct ThumbnailData {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

pub struct ThumbnailRequest {
    pub path: PathBuf,
    pub mpv_path: PathBuf,
}

pub struct ThumbnailResult {
    pub path: PathBuf,
    pub result: Result<ThumbnailData, String>,
}

pub fn run_worker(
    requests: Receiver<ThumbnailRequest>,
    results: Sender<ThumbnailResult>,
    wake_ui: impl Fn() + Send + Sync + 'static,
    ui_hidden: Arc<AtomicBool>,
) {
    while let Ok(first) = requests.recv() {
        // En tray, personne ne voit les miniatures : le décodage attend le
        // retour de la fenêtre au lieu de consommer un cœur en arrière-plan.
        while ui_hidden.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(250));
        }
        // Le masquage vide la carte des miniatures côté UI, donc la
        // réouverture peut redemander des chemins déjà en file : on
        // déduplique le lot en attente avant de décoder.
        let mut batch = vec![first];
        while let Ok(request) = requests.try_recv() {
            batch.push(request);
        }
        for request in dedupe_requests(batch) {
            let result = load_thumbnail(&request.path, &request.mpv_path, &cache_directory());
            if results
                .send(ThumbnailResult {
                    path: request.path,
                    result,
                })
                .is_err()
            {
                return;
            }
            wake_ui();
        }
    }
}

fn dedupe_requests(requests: Vec<ThumbnailRequest>) -> Vec<ThumbnailRequest> {
    let mut seen = HashSet::new();
    requests
        .into_iter()
        .filter(|request| seen.insert(request.path.clone()))
        .collect()
}

fn cache_directory() -> PathBuf {
    Config::path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("thumbnails")
}

fn load_thumbnail(path: &Path, mpv_path: &Path, cache_dir: &Path) -> Result<ThumbnailData, String> {
    let metadata = fs::metadata(path)
        .map_err(|err| format!("Lecture des informations du média impossible : {err}"))?;
    let cache_path = cache_path(path, &metadata, cache_dir);
    if let Ok(image) = image::open(&cache_path) {
        return Ok(to_thumbnail_data(image));
    }

    fs::create_dir_all(cache_dir)
        .map_err(|err| format!("Création du cache des miniatures impossible : {err}"))?;
    let image = if media::is_video(path) {
        extract_video_frame(path, mpv_path, &cache_path)?
    } else {
        image::open(path).map_err(|err| format!("Lecture de l'image impossible : {err}"))?
    };
    let thumbnail = resize_thumbnail(image);
    thumbnail
        .save_with_format(&cache_path, ImageFormat::Png)
        .map_err(|err| format!("Écriture de la miniature impossible : {err}"))?;
    Ok(to_thumbnail_data(thumbnail))
}

fn cache_path(path: &Path, metadata: &fs::Metadata, cache_dir: &Path) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    "livepaper-thumbnail-v1".hash(&mut hasher);
    path.hash(&mut hasher);
    metadata.len().hash(&mut hasher);
    metadata.modified().ok().hash(&mut hasher);
    cache_dir.join(format!("{:016x}.png", hasher.finish()))
}

fn resize_thumbnail(image: DynamicImage) -> DynamicImage {
    DynamicImage::ImageRgba8(
        image
            .thumbnail(THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT)
            .to_rgba8(),
    )
}

fn to_thumbnail_data(image: DynamicImage) -> ThumbnailData {
    let rgba = image.to_rgba8();
    ThumbnailData {
        size: [rgba.width() as usize, rgba.height() as usize],
        rgba: rgba.into_raw(),
    }
}

fn extract_video_frame(
    path: &Path,
    mpv_path: &Path,
    cache_path: &Path,
) -> Result<DynamicImage, String> {
    let cache_dir = cache_path
        .parent()
        .ok_or_else(|| "Dossier de cache invalide".to_string())?;
    let frame_dir = cache_dir.join(format!(
        "{}.frames",
        cache_path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("thumbnail")
    ));
    if frame_dir.exists() {
        fs::remove_dir_all(&frame_dir)
            .map_err(|err| format!("Nettoyage du cache temporaire impossible : {err}"))?;
    }
    fs::create_dir_all(&frame_dir)
        .map_err(|err| format!("Création du cache temporaire impossible : {err}"))?;

    let result = write_first_video_frame(path, mpv_path, &frame_dir).and_then(|()| {
        let entries = fs::read_dir(&frame_dir)
            .map_err(|err| format!("Lecture de la première image vidéo impossible : {err}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|err| format!("Lecture de la première image vidéo impossible : {err}"))?;
        let mut frames = entries
            .into_iter()
            .map(|entry| entry.path())
            .filter(|frame| frame.extension().is_some_and(|ext| ext == "png"))
            .collect::<Vec<_>>();
        frames.sort();
        let frame = frames
            .first()
            .ok_or_else(|| "mpv n'a produit aucune image d'aperçu".to_string())?;
        let reader = image::ImageReader::open(frame)
            .map_err(|err| format!("Lecture de la première image vidéo impossible : {err}"))?;
        reader
            .decode()
            .map_err(|err| format!("Lecture de la première image vidéo impossible : {err}"))
    });

    match fs::remove_dir_all(&frame_dir) {
        Ok(()) => result,
        Err(cleanup_error) => match result {
            Ok(_) => Err(format!(
                "Nettoyage du cache temporaire impossible : {cleanup_error}"
            )),
            Err(error) => Err(format!("{error}; nettoyage impossible : {cleanup_error}")),
        },
    }
}

fn write_first_video_frame(path: &Path, mpv_path: &Path, output_dir: &Path) -> Result<(), String> {
    let mut command = Command::new(mpv_path);
    command
        .args([
            "--no-config",
            "--no-audio",
            "--vo=image",
            "--vo-image-format=png",
            "--frames=1",
            "--start=0",
        ])
        .arg(format!("--vo-image-outdir={}", output_dir.display()))
        .arg("--")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = command
        .spawn()
        .map_err(|err| format!("Lancement de mpv pour l'aperçu impossible : {err}"))?;
    let deadline = Instant::now() + VIDEO_FRAME_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                return Err(format!(
                    "mpv n'a pas pu générer l'aperçu vidéo (code {status})"
                ));
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(40)),
            Ok(None) => {
                stop_child(&mut child).map_err(|err| format!("mpv a dépassé le délai : {err}"))?;
                return Err("Génération de la miniature vidéo expirée".to_string());
            }
            Err(err) => {
                let stop_result = stop_child(&mut child);
                return match stop_result {
                    Ok(()) => Err(format!("Vérification de mpv impossible : {err}")),
                    Err(stop_error) => Err(format!(
                        "Vérification de mpv impossible : {err}; arrêt impossible : {stop_error}"
                    )),
                };
            }
        }
    }
}

fn stop_child(child: &mut Child) -> Result<(), String> {
    if let Err(kill_error) = child.kill() {
        return match child.try_wait() {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(format!("mpv est toujours actif : {kill_error}")),
            Err(wait_error) => Err(format!(
                "mpv n'a pas pu être arrêté : {kill_error}; vérification impossible : {wait_error}"
            )),
        };
    }
    child
        .wait()
        .map(|_| ())
        .map_err(|err| format!("Attente de l'arrêt de mpv impossible : {err}"))
}

#[cfg(test)]
mod tests {
    use super::{ThumbnailRequest, dedupe_requests, load_thumbnail, resize_thumbnail};
    use image::{DynamicImage, ImageBuffer, Rgba};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

    fn temporary_directory() -> PathBuf {
        std::env::temp_dir().join(format!(
            "livepaper-thumbnail-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn duplicate_thumbnail_requests_are_decoded_once() {
        let request = |path: &str| ThumbnailRequest {
            path: PathBuf::from(path),
            mpv_path: PathBuf::from("mpv.exe"),
        };
        let deduped = dedupe_requests(vec![
            request("a.jpg"),
            request("b.mp4"),
            request("a.jpg"),
            request("a.jpg"),
            request("b.mp4"),
        ]);

        let paths: Vec<PathBuf> = deduped.into_iter().map(|request| request.path).collect();
        assert_eq!(paths, vec![PathBuf::from("a.jpg"), PathBuf::from("b.mp4")]);
    }

    #[test]
    fn image_thumbnail_is_scaled_down_without_changing_aspect_ratio() {
        let image =
            DynamicImage::ImageRgba8(ImageBuffer::from_pixel(512, 256, Rgba([40, 80, 120, 255])));

        let thumbnail = resize_thumbnail(image);

        assert_eq!(thumbnail.width(), 256);
        assert_eq!(thumbnail.height(), 128);
    }

    #[test]
    fn image_thumbnail_is_written_to_disk_cache() {
        let directory = temporary_directory();
        fs::create_dir_all(&directory).expect("create test directory");
        let source = directory.join("source.png");
        let cache = directory.join("cache");
        ImageBuffer::from_pixel(400, 200, Rgba::<u8>([40, 80, 120, 255]))
            .save(&source)
            .expect("write test image");

        let thumbnail = load_thumbnail(&source, PathBuf::from("mpv.exe").as_path(), &cache)
            .expect("load image thumbnail");

        assert_eq!(thumbnail.size, [256, 128]);
        assert_eq!(fs::read_dir(&cache).expect("read cache").count(), 1);
        fs::remove_dir_all(directory).expect("remove test directory");
    }
}
