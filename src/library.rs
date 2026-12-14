use crate::media;
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

const WATCH_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MediaFilter {
    #[default]
    All,
    Videos,
    Images,
}

impl MediaFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Tous les médias",
            Self::Videos => "Vidéos",
            Self::Images => "Images",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibrarySort {
    #[default]
    NameAscending,
    NameDescending,
    RecentlyAdded,
}

impl LibrarySort {
    pub fn label(self) -> &'static str {
        match self {
            Self::NameAscending => "Nom : A à Z",
            Self::NameDescending => "Nom : Z à A",
            Self::RecentlyAdded => "Ajout récent",
        }
    }
}

pub struct FolderScanResult {
    pub folder: PathBuf,
    pub result: Result<Vec<PathBuf>, String>,
}

pub fn collect_media(path: &Path) -> io::Result<Vec<PathBuf>> {
    let metadata = std::fs::metadata(path)?;
    if metadata.is_file() {
        return Ok(if media::is_media(path) {
            vec![path.to_path_buf()]
        } else {
            Vec::new()
        });
    }
    if !metadata.is_dir() {
        return Ok(Vec::new());
    }

    let mut files = Vec::new();
    collect_directory(path, &mut files)?;
    Ok(files)
}

fn collect_directory(directory: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_directory(&path, files)?;
        } else if file_type.is_file() && media::is_media(&path) {
            files.push(path);
        }
    }
    Ok(())
}

pub fn filtered_library(
    library: &[PathBuf],
    search: &str,
    filter: MediaFilter,
    sort: LibrarySort,
) -> Vec<usize> {
    let query = search.trim().to_lowercase();
    let mut items: Vec<_> = library
        .iter()
        .enumerate()
        .filter(|(_, path)| match filter {
            MediaFilter::All => media::is_media(path),
            MediaFilter::Videos => media::is_video(path),
            MediaFilter::Images => media::is_media(path) && !media::is_video(path),
        })
        .filter(|(_, path)| {
            query.is_empty() || path.to_string_lossy().to_lowercase().contains(&query)
        })
        .map(|(index, path)| {
            let name = if matches!(
                sort,
                LibrarySort::NameAscending | LibrarySort::NameDescending
            ) {
                Some(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase(),
                )
            } else {
                None
            };
            (index, name)
        })
        .collect();

    items.sort_by(
        |(left_index, left_name), (right_index, right_name)| match sort {
            LibrarySort::NameAscending => left_name
                .as_deref()
                .cmp(&right_name.as_deref())
                .then_with(|| library[*left_index].cmp(&library[*right_index])),
            LibrarySort::NameDescending => right_name
                .as_deref()
                .cmp(&left_name.as_deref())
                .then_with(|| library[*left_index].cmp(&library[*right_index])),
            LibrarySort::RecentlyAdded => right_index.cmp(left_index),
        },
    );
    items.into_iter().map(|(index, _)| index).collect()
}

pub fn start_folder_watcher(
    wake_ui: impl Fn() + Send + Sync + 'static,
) -> io::Result<(Sender<Vec<PathBuf>>, Receiver<FolderScanResult>)> {
    let (folder_sender, folder_requests) = mpsc::channel::<Vec<PathBuf>>();
    let (result_sender, results) = mpsc::channel();
    thread::Builder::new()
        .name("livepaper-folder-watch".to_string())
        .spawn(move || {
            let mut folders = Vec::new();
            let mut next_scan = Instant::now();
            loop {
                let timeout = if folders.is_empty() {
                    WATCH_INTERVAL
                } else {
                    next_scan.saturating_duration_since(Instant::now())
                };
                match folder_requests.recv_timeout(timeout) {
                    Ok(updated_folders) => {
                        let mut seen = HashSet::new();
                        folders = updated_folders
                            .into_iter()
                            .filter(|folder| seen.insert(folder.clone()))
                            .collect();
                        next_scan = Instant::now();
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }

                if folders.is_empty() || Instant::now() < next_scan {
                    continue;
                }
                for folder in &folders {
                    crate::diag::bump(&crate::diag::WATCHER_SCANS);
                    let result = collect_media(folder).map_err(|error| {
                        format!(
                            "Analyse du dossier {} impossible : {error}",
                            folder.display()
                        )
                    });
                    if result_sender
                        .send(FolderScanResult {
                            folder: folder.clone(),
                            result,
                        })
                        .is_err()
                    {
                        return;
                    }
                    wake_ui();
                }
                next_scan = Instant::now() + WATCH_INTERVAL;
            }
        })?;
    Ok((folder_sender, results))
}

#[cfg(test)]
mod tests {
    use super::{LibrarySort, MediaFilter, collect_media, filtered_library, start_folder_watcher};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn temp_dir(label: &str) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        std::env::temp_dir().join(format!(
            "livepaper-library-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn media_collection_recurses_and_ignores_unsupported_files() {
        let root = temp_dir("collect");
        let nested = root.join("nested");
        fs::create_dir_all(&nested).expect("create nested directory");
        let video = root.join("clip.MP4");
        let image = nested.join("image.bmp");
        fs::write(&video, []).expect("create video fixture");
        fs::write(&image, []).expect("create image fixture");
        fs::write(nested.join("notes.txt"), []).expect("create ignored fixture");

        let mut actual = collect_media(&root).expect("collect media");
        actual.sort();
        let mut expected = vec![video, image];
        expected.sort();
        assert_eq!(actual, expected);

        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn filter_and_sort_keep_original_library_indices() {
        let library = vec![
            PathBuf::from(r"C:\Wallpapers\z-video.mp4"),
            PathBuf::from(r"C:\Wallpapers\b-image.png"),
            PathBuf::from(r"C:\Wallpapers\a-video.mkv"),
        ];

        let videos = filtered_library(
            &library,
            "VIDEO",
            MediaFilter::Videos,
            LibrarySort::NameAscending,
        );
        assert_eq!(videos, vec![2, 0]);
        assert_eq!(
            filtered_library(
                &library,
                "",
                MediaFilter::Images,
                LibrarySort::RecentlyAdded
            ),
            vec![1]
        );
    }

    #[test]
    fn folder_watcher_scans_asynchronously_after_registration() {
        let root = temp_dir("watch");
        fs::create_dir_all(&root).expect("create watched directory");
        let media_path = root.join("new-wallpaper.mp4");
        fs::write(&media_path, []).expect("create media fixture");

        let (requests, results) = start_folder_watcher(|| {}).expect("start folder watcher");
        requests
            .send(vec![root.clone()])
            .expect("register watched directory");
        let scan = results
            .recv_timeout(Duration::from_secs(2))
            .expect("receive asynchronous folder scan");

        assert_eq!(scan.folder, root);
        assert_eq!(scan.result.expect("successful scan"), vec![media_path]);

        drop(requests);
        fs::remove_dir_all(root).expect("remove test directory");
    }
}
