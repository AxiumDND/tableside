//! Background detection of changes to files in an open campaign.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, SystemTime};

use crate::layout::{is_note_ext, should_skip_campaign_dir};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    directory: bool,
    len: u64,
    modified: Option<SystemTime>,
    content: Option<u64>,
    #[cfg(unix)]
    inode: (u64, i64, i64),
}

pub type Snapshot = BTreeMap<String, Stamp>;

pub fn snapshot(root: &Path) -> std::io::Result<Snapshot> {
    if !std::fs::metadata(root)?.is_dir() {
        return Err(std::io::Error::other("Campaign folder is unavailable"));
    }
    let mut out = Snapshot::new();
    let walk = walkdir::WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            if name.starts_with('.') {
                return false;
            }
            !(entry.file_type().is_dir() && should_skip_campaign_dir(&name))
        });
    for entry in walk.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Ok(rel) = entry.path().strip_prefix(root) else {
            continue;
        };
        let ext = entry
            .path()
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy().to_ascii_lowercase()))
            .unwrap_or_default();
        let content = if meta.is_file()
            && meta.len() <= 2 * 1024 * 1024
            && (is_note_ext(&ext) || ext == ".json")
        {
            std::fs::read(entry.path()).ok().map(|bytes| {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                bytes.hash(&mut hasher);
                hasher.finish()
            })
        } else {
            None
        };
        #[cfg(unix)]
        let inode = {
            use std::os::unix::fs::MetadataExt;
            (meta.ino(), meta.ctime(), meta.ctime_nsec())
        };
        let directory = meta.is_dir();
        out.insert(
            rel.to_string_lossy().replace('\\', "/"),
            Stamp {
                directory,
                len: if directory { 0 } else { meta.len() },
                modified: if directory {
                    None
                } else {
                    meta.modified().ok()
                },
                content,
                #[cfg(unix)]
                inode: if directory { (inode.0, 0, 0) } else { inode },
            },
        );
    }
    Ok(out)
}

pub fn changed_paths(before: &Snapshot, after: &Snapshot) -> BTreeSet<String> {
    let mut changed = BTreeSet::new();
    for (path, stamp) in before {
        if after.get(path) != Some(stamp) {
            changed.insert(path.clone());
        }
    }
    for path in after.keys() {
        if !before.contains_key(path) {
            changed.insert(path.clone());
        }
    }
    changed
}

pub struct Watcher {
    pub folder: PathBuf,
    rx: Receiver<BTreeSet<String>>,
    _stop: Sender<()>,
}

impl Watcher {
    pub fn start(folder: PathBuf, interval: Duration, wake: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let (stop, stopped) = mpsc::channel::<()>();
        let initial = snapshot(&folder).ok();
        let root = folder.clone();
        thread::spawn(move || {
            let mut previous = initial;
            let mut pending: Option<Snapshot> = None;
            loop {
                match stopped.recv_timeout(interval) {
                    Err(RecvTimeoutError::Timeout) => {}
                    _ => break,
                }
                let Ok(current) = snapshot(&root) else {
                    pending = None;
                    continue;
                };
                let Some(before) = previous.as_ref() else {
                    previous = Some(current);
                    continue;
                };
                if before == &current {
                    pending = None;
                    continue;
                }
                // Wait for a stable scan so files being written are not read halfway.
                if pending.as_ref() != Some(&current) {
                    pending = Some(current);
                    continue;
                }
                let changes = changed_paths(before, &current);
                previous = Some(current);
                pending = None;
                if tx.send(changes).is_err() {
                    break;
                }
                wake();
            }
        });
        Self {
            folder,
            rx,
            _stop: stop,
        }
    }

    pub fn take_changes(&self) -> BTreeSet<String> {
        self.rx.try_iter().flatten().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_created_modified_and_deleted_files_and_empty_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("Note.md"), "one").unwrap();
        std::fs::write(root.join("Gone.md"), "gone").unwrap();
        let before = snapshot(root).unwrap();

        std::fs::write(root.join("Note.md"), "two").unwrap();
        std::fs::remove_file(root.join("Gone.md")).unwrap();
        std::fs::write(root.join("New.md"), "new").unwrap();
        std::fs::create_dir(root.join("Empty")).unwrap();
        std::fs::create_dir(root.join(".obsidian")).unwrap();
        std::fs::write(root.join(".obsidian/state.json"), "{}").unwrap();

        let after = snapshot(root).unwrap();
        let expected: BTreeSet<String> = ["Empty", "Gone.md", "New.md", "Note.md"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(changed_paths(&before, &after), expected);
    }

    #[test]
    fn background_watcher_reports_changes() {
        let dir = tempfile::tempdir().unwrap();
        let watcher = Watcher::start(dir.path().to_path_buf(), Duration::from_millis(20), || {});
        std::fs::write(dir.path().join("New.md"), "# New").unwrap();
        let changes = watcher
            .rx
            .recv_timeout(Duration::from_secs(5))
            .expect("change notification");
        assert!(changes.contains("New.md"));
    }
}
