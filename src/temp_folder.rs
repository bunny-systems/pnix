use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{env, fs, process, thread};

static FOLDERS: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

pub(crate) struct TempFolder {
    path: PathBuf,
}

impl TempFolder {
    pub(crate) fn new() -> Result<TempFolder, String> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let mut folders = folders();

        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!("pnix-{}-{number}", process::id()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    folders.insert(path.clone());
                    return Ok(TempFolder { path });
                }
                // Left behind by an earlier run that was stopped.
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(format!("could not create `{}`: {error}", path.display()));
                }
            }
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        remove(&self.path);
        folders().remove(&self.path);
    }
}

// No folder is created while the result is held.
pub(crate) fn remove_all_folders() -> MutexGuard<'static, BTreeSet<PathBuf>> {
    let folders = folders();
    for path in folders.iter() {
        remove(path);
    }
    folders
}

fn folders() -> MutexGuard<'static, BTreeSet<PathBuf>> {
    FOLDERS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn remove(path: &Path) {
    const TRIES: u32 = 5;

    for _ in 0..TRIES {
        if fs::remove_dir_all(path).is_ok() || !path.exists() {
            return;
        }
        // A copy from the Nix store is read-only, and a stopped program may still be writing.
        let _ = Command::new("chmod")
            .args(["-R", "u+w"])
            .arg(path)
            .stderr(Stdio::null())
            .status();
        thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_only_copy_is_removed() {
        let temp = TempFolder::new().unwrap();
        let path = temp.path().to_owned();
        let inner = path.join("inner");
        fs::create_dir(&inner).unwrap();
        fs::write(inner.join("file"), "").unwrap();
        let mut permissions = fs::metadata(&inner).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&inner, permissions).unwrap();

        drop(temp);
        assert!(!path.exists());
    }

    #[test]
    fn a_folder_from_an_earlier_run_is_not_reused() {
        let first = TempFolder::new().unwrap();
        let (start, number) = first.path().to_str().unwrap().rsplit_once('-').unwrap();
        let number: usize = number.parse().unwrap();
        let left_behind: Vec<PathBuf> = (1..=20)
            .map(|next| PathBuf::from(format!("{start}-{}", number + next)))
            .filter(|path| fs::create_dir(path).is_ok())
            .collect();

        let next = TempFolder::new();
        for path in &left_behind {
            fs::remove_dir(path).unwrap();
        }
        assert!(!left_behind.contains(&next.unwrap().path));
    }
}
