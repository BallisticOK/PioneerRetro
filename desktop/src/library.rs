use lofty::{
    file::{AudioFile, TaggedFileExt},
    tag::{Accessor, ItemKey},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::{SystemTime, UNIX_EPOCH},
};
use walkdir::WalkDir;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Track {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub year: u32,
    pub number: u32,
    pub disc: u32,
    pub duration: f32,
    pub bitrate: u32,
    pub sample_rate: u32,
    pub format: String,
    pub added: u64,
    pub art: Vec<u8>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Playlist {
    pub name: String,
    pub tracks: Vec<String>,
    #[serde(default)]
    pub folder: Option<PathBuf>,
}
pub enum Scan {
    Progress(String),
    Track(Track),
    FolderComplete(PathBuf, HashSet<String>),
    Error(String),
    Done,
}
pub fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .map(|x| {
            matches!(
                x.to_ascii_lowercase().as_str(),
                "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a"
            )
        })
        .unwrap_or(false)
}
pub fn metadata(path: &Path) -> Track {
    let mut t = Track {
        path: path
            .canonicalize()
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .into_owned(),
        title: path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        artist: "Unknown artist".into(),
        album: "Unknown album".into(),
        genre: "Unknown genre".into(),
        format: path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_uppercase(),
        added: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        ..Default::default()
    };
    if let Ok(f) = lofty::read_from_path(path) {
        let p = f.properties();
        t.duration = p.duration().as_secs_f32();
        t.sample_rate = p.sample_rate().unwrap_or(0);
        t.bitrate = p.audio_bitrate().unwrap_or(0);
        if let Some(tag) = f.primary_tag().or_else(|| f.first_tag()) {
            if let Some(v) = tag.title() {
                t.title = v.into_owned()
            }
            if let Some(v) = tag.artist() {
                t.artist = v.into_owned()
            }
            if let Some(v) = tag.album() {
                t.album = v.into_owned()
            }
            if let Some(v) = tag.genre() {
                t.genre = v.into_owned()
            }
            t.album_artist = tag
                .get_string(&ItemKey::AlbumArtist)
                .unwrap_or("")
                .to_owned();
            t.year = tag.year().unwrap_or(0);
            t.number = tag.track().unwrap_or(0);
            t.disc = tag.disk().unwrap_or(0);
            if let Some(p) = tag.pictures().first() {
                if let Ok(im) = image::load_from_memory(p.data()) {
                    let mut out = std::io::Cursor::new(Vec::new());
                    if im
                        .thumbnail(256, 256)
                        .write_to(&mut out, image::ImageFormat::Png)
                        .is_ok()
                    {
                        t.art = out.into_inner()
                    }
                }
            }
        }
    }
    t
}
pub fn scan(paths: Vec<PathBuf>, mut known: HashSet<String>) -> Receiver<Scan> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for root in paths {
            if tx.send(Scan::Progress(root.display().to_string())).is_err() {
                return;
            }
            if root.is_dir() {
                let canonical = match root.canonicalize() {
                    Ok(path) => path,
                    Err(e) => {
                        let _ = tx.send(Scan::Error(format!("{}: {e}", root.display())));
                        continue;
                    }
                };
                let mut members = HashSet::new();
                let mut complete = true;
                for entry in WalkDir::new(&canonical).follow_links(false) {
                    match entry {
                        Ok(e) if e.file_type().is_file() && supported(e.path()) => {
                            match e.path().canonicalize() {
                                Ok(path) => {
                                    let key = path.to_string_lossy().into_owned();
                                    members.insert(key.clone());
                                    if known.insert(key)
                                        && tx.send(Scan::Track(metadata(&path))).is_err()
                                    {
                                        return;
                                    }
                                }
                                Err(e) => {
                                    complete = false;
                                    let _ = tx.send(Scan::Error(e.to_string()));
                                }
                            }
                        }
                        Err(e) => {
                            complete = false;
                            let _ = tx.send(Scan::Error(e.to_string()));
                        }
                        _ => {}
                    }
                }
                if complete && tx.send(Scan::FolderComplete(canonical, members)).is_err() {
                    return;
                }
            } else if root.is_file() && supported(&root) {
                let _ = tx.send(Scan::Track(metadata(&root)));
            } else {
                let _ = tx.send(Scan::Error(format!("Unavailable: {}", root.display())));
            }
        }
        let _ = tx.send(Scan::Done);
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scan_and_artwork() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures");
        let rx = scan(vec![root], HashSet::new());
        let mut tracks = Vec::new();
        loop {
            match rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap() {
                Scan::Track(t) => tracks.push(t),
                Scan::Done => break,
                Scan::Error(e) => panic!("{e}"),
                _ => {}
            }
        }
        assert_eq!(tracks.len(), 7);
        let art = tracks.iter().find(|t| t.title == "Artwork Tone").unwrap();
        assert!(!art.art.is_empty());
        assert_eq!(art.artist, "Retro Test");
    }
}

// Folder discs use metadata order when available, then numeric filename order.
pub fn sync_folder_disc(
    playlists: &mut Vec<Playlist>,
    folder: &Path,
    tracks: &[Track],
    paths: &HashSet<String>,
) -> bool {
    let root = folder.to_path_buf();
    let mut members: Vec<_> = tracks.iter().filter(|t| paths.contains(&t.path)).collect();
    if members.len() != paths.len() {
        return false;
    }
    members.sort_by_cached_key(|t| {
        let path = Path::new(&t.path)
            .strip_prefix(&root)
            .unwrap_or(Path::new(&t.path));
        (
            t.disc.max(1),
            if t.number == 0 { u32::MAX } else { t.number },
            natural_key(&path.to_string_lossy()),
        )
    });
    let paths: Vec<_> = members.into_iter().map(|t| t.path.clone()).collect();
    if let Some(disc) = playlists
        .iter_mut()
        .find(|p| p.folder.as_ref().is_some_and(|f| f == &root))
    {
        if disc.tracks == paths {
            return false;
        }
        disc.folder = Some(root);
        disc.tracks = paths;
    } else {
        let base = folder
            .file_name()
            .unwrap_or(folder.as_os_str())
            .to_string_lossy()
            .into_owned();
        let mut name = base.clone();
        let mut suffix = 2;
        while playlists.iter().any(|p| p.name == name) {
            name = format!("{base} ({suffix})");
            suffix += 1;
        }
        playlists.push(Playlist {
            name,
            tracks: paths,
            folder: Some(root),
        });
    }
    true
}

fn natural_key(path: &str) -> String {
    let mut result = String::new();
    let mut digits = String::new();
    for c in path.to_lowercase().chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            if !digits.is_empty() {
                result.push_str(&format!(
                    "{:020}",
                    digits.parse::<u64>().unwrap_or(u64::MAX)
                ));
                digits.clear();
            }
            result.push(c);
        }
    }
    result
}

#[cfg(test)]
mod disc_tests {
    use super::*;
    #[test]
    fn folders_create_ordered_discs_without_overwriting_manual_playlists() {
        let folder = PathBuf::from("Music/Album");
        let tracks: Vec<_> = [
            "Music/Album/10.wav",
            "Music/Album/2.wav",
            "Music/AlbumExtra/1.wav",
        ]
        .iter()
        .map(|p| Track {
            path: (*p).into(),
            ..Default::default()
        })
        .collect();
        let mut playlists = vec![Playlist {
            name: "Album".into(),
            ..Default::default()
        }];
        let mut paths = HashSet::from([tracks[0].path.clone(), tracks[1].path.clone()]);
        assert!(sync_folder_disc(&mut playlists, &folder, &tracks, &paths));
        assert!(!sync_folder_disc(&mut playlists, &folder, &tracks, &paths));
        assert_eq!(playlists.len(), 2);
        assert_eq!(playlists[1].name, "Album (2)");
        assert_eq!(
            playlists[1].tracks,
            ["Music/Album/2.wav", "Music/Album/10.wav"]
        );
        paths.remove(&tracks[0].path);
        assert!(sync_folder_disc(&mut playlists, &folder, &tracks, &paths));
        assert_eq!(playlists[1].tracks, ["Music/Album/2.wav"]);
        paths.clear();
        assert!(sync_folder_disc(&mut playlists, &folder, &tracks, &paths));
        assert!(playlists[1].tracks.is_empty());
        assert_eq!(playlists[0].name, "Album");
    }
}
