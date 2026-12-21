//! Putting a download's files in place, all of them or none.
//!
//! A download stages every file beside its destination, verified, and only
//! then is anything replaced. [`Swap::put_in_place`] sets each old file
//! aside as `<file>.replaced` and renames the new one in; the model is then
//! registered, and [`Swap::commit`] drops the old copies, or
//! [`Swap::roll_back`] puts every one back.
//!
//! An old file is set aside by a hard link, so its path is never without a
//! file while a new one is renamed over it. Where the file system has no
//! links it is renamed aside, and its path is empty for a moment.
//!
//! A process killed half-way leaves what it had done. The old copies are
//! beside the files that replaced them, and the next download of the model
//! takes it from there: it keeps each new file by its SHA-256, fetches what
//! is missing, and drops the old copy of each file once its own swap holds.
//!
//! Everything here waits on the file system: call it off the async threads.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use gglib_core::download::DownloadError;
use gglib_core::services::{remove_if_there, set_aside_copy};

use crate::executor::{Landed, Seen};

/// One file of a download, verified: where it goes, and whether it is there
/// or staged beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LandedFile {
    /// The file's destination.
    pub path: PathBuf,
    /// Whether it is there already, or where it is staged.
    pub landed: Landed,
}

impl LandedFile {
    /// Whether the file is still the one verified: in place, of the size
    /// and modification time it had. A staged file has only just been read.
    fn is_as_verified(&self) -> bool {
        match &self.landed {
            Landed::Adopted(seen) | Landed::AsRecorded(seen) | Landed::Beside(seen) => {
                Seen::at(&self.path) == *seen
            }
            Landed::Staged(_) => true,
        }
    }
}

#[cfg(test)]
impl LandedFile {
    /// A file in place at `path`, as it is now.
    pub(crate) fn in_place(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        Self {
            landed: Landed::Adopted(Seen::at(&path)),
            path,
        }
    }
}

/// How an old file was set aside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aside {
    /// Linked: until the new file is renamed over it, it is in both places.
    Linked,
    /// Renamed: it is at its set-aside name alone.
    Moved,
}

/// One file of a swap.
#[derive(Debug)]
struct Step {
    /// The file's destination.
    dest: PathBuf,
    /// Where the verified new file was staged.
    part: PathBuf,
    /// How the file it replaces was set aside; `None` when there was none.
    aside: Option<Aside>,
    /// Whether the new file was renamed in.
    placed: bool,
}

/// A download's files put in place, with what they replaced still beside
/// them.
#[derive(Debug, Default)]
#[must_use = "a swap is committed or rolled back"]
pub(super) struct Swap {
    /// Each file staged, in the order it was put in place.
    steps: Vec<Step>,
    /// Each file that was in place already, in a download's folder.
    matched: Vec<PathBuf>,
}

impl Swap {
    /// Put every staged file of `files` in place, the old file of each set
    /// aside.
    ///
    /// # Errors
    ///
    /// When a file that was in place already is gone or another by now,
    /// before anything is touched; and when a file cannot be set aside or
    /// renamed in. Every file is then as it was, the new ones staged again,
    /// and the error names the file, and any that could not be put back.
    pub(super) fn put_in_place(files: &[LandedFile]) -> Result<Self, DownloadError> {
        if let Some(file) = files.iter().find(|file| !file.is_as_verified()) {
            return Err(DownloadError::other(format!(
                "{} was changed or removed while the download ran",
                file.path.display()
            )));
        }
        let mut swap = Self::default();
        for file in files {
            let part = match &file.landed {
                Landed::Staged(part) => part,
                Landed::Adopted(_) | Landed::AsRecorded(_) => {
                    swap.matched.push(file.path.clone());
                    continue;
                }
                Landed::Beside(_) => continue,
            };
            if let Err(error) = swap.place(part, &file.path) {
                let said = format!(
                    "{} could not be put in place: {error}{}",
                    file.path.display(),
                    swap.roll_back()
                );
                return Err(DownloadError::io("rename", said));
            }
        }
        Ok(swap)
    }

    /// Set aside the file at `dest`, when there is one, and rename `part` to
    /// it.
    fn place(&mut self, part: &Path, dest: &Path) -> io::Result<()> {
        let aside = set_aside(dest)?;
        self.steps.push(Step {
            dest: dest.to_path_buf(),
            part: part.to_path_buf(),
            aside,
            placed: false,
        });
        std::fs::rename(part, dest)?;
        if let Some(step) = self.steps.last_mut() {
            step.placed = true;
        }
        Ok(())
    }

    /// The new files stay: drop the copies of the old ones, and any an
    /// earlier swap left beside a file that was in place already. One that
    /// cannot be deleted is logged and left for the next download.
    pub(super) fn commit(self) {
        let replaced = self.steps.iter().map(|step| &step.dest);
        for dest in replaced.chain(&self.matched) {
            let copy = set_aside_copy(dest);
            if let Err(error) = remove_if_there(&copy) {
                tracing::warn!(path = %copy.display(), %error, "An old copy could not be deleted");
            }
        }
    }

    /// Put every old file back and stage every new one again, so another try
    /// fetches nothing twice. A file that replaced none is taken out.
    ///
    /// Answers what to add to the error that led here: nothing, or each old
    /// file that could not be put back and where it is.
    pub(super) fn roll_back(self) -> String {
        let mut left = String::new();
        for step in self.steps.iter().rev() {
            if let Err(error) = step.undo() {
                tracing::error!(path = %step.dest.display(), %error, "An old file was not put back");
                let _ = write!(
                    left,
                    ". {} could not be put back: {error}. Its old copy is {}",
                    step.dest.display(),
                    set_aside_copy(&step.dest).display()
                );
            }
        }
        left
    }
}

impl Step {
    /// Undo this step: the old file, when there was one, is at its
    /// destination again, and the new one is staged.
    fn undo(&self) -> io::Result<()> {
        let aside = set_aside_copy(&self.dest);
        match (self.placed, self.aside) {
            (true, Some(_)) => {
                // Linked first, so the destination always holds one of the
                // two. The bytes are fetched again when neither works.
                if std::fs::hard_link(&self.dest, &self.part).is_err() {
                    let _ = std::fs::rename(&self.dest, &self.part);
                }
                std::fs::rename(&aside, &self.dest)
            }
            (true, None) => std::fs::rename(&self.dest, &self.part),
            (false, Some(Aside::Moved)) => std::fs::rename(&aside, &self.dest),
            // Both names are the old file: only the second one goes.
            (false, Some(Aside::Linked)) => {
                if let Err(error) = remove_if_there(&aside) {
                    tracing::warn!(path = %aside.display(), %error, "A copy could not be deleted");
                }
                Ok(())
            }
            (false, None) => Ok(()),
        }
    }
}

/// Set the file at `dest` aside, and say how; `None` when there is none.
///
/// A copy an earlier swap left is dropped first. With nothing at `dest` that
/// copy is the only old file there is, so it is taken for this swap's.
fn set_aside(dest: &Path) -> io::Result<Option<Aside>> {
    let aside = set_aside_copy(dest);
    let Ok(there) = std::fs::symlink_metadata(dest) else {
        return Ok(is_there(&aside).then_some(Aside::Moved));
    };
    if there.is_dir() {
        return Err(io::Error::other("a folder is there"));
    }
    remove_if_there(&aside)?;
    if std::fs::hard_link(dest, &aside).is_ok() {
        return Ok(Some(Aside::Linked));
    }
    std::fs::rename(dest, &aside)?;
    Ok(Some(Aside::Moved))
}

/// Whether anything is at `path`, a link to nothing included.
fn is_there(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

#[cfg(test)]
#[path = "swap_tests.rs"]
mod tests;
