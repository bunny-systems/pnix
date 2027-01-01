use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, process};

pub(crate) struct TempFolder {
    path: PathBuf,
}

impl TempFolder {
    pub(crate) fn new() -> Result<TempFolder, String> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);

        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!("pnix-{}-{number}", process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(TempFolder { path }),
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
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
