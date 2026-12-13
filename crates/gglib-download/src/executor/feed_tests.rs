//! A slow disk for a test, by the file it downloads to.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// The writes still to slow down for each destination, and by how much.
fn slowed() -> &'static Mutex<HashMap<PathBuf, (usize, Duration)>> {
    static SLOWED: OnceLock<Mutex<HashMap<PathBuf, (usize, Duration)>>> = OnceLock::new();
    SLOWED.get_or_init(Mutex::default)
}

/// Slow each of the next `writes` hand-overs of the download to `dest` by
/// `by`, as a disk that takes that long to take them would.
pub(crate) fn slow_disk_for(dest: &Path, writes: usize, by: Duration) {
    slowed()
        .lock()
        .unwrap()
        .insert(dest.to_path_buf(), (writes, by));
}

/// Wait as long as the disk of the download to `dest` is slowed by, once.
pub(super) async fn slow_disk(dest: &Path) {
    let wait = {
        let mut slowed = slowed().lock().unwrap();
        match slowed.get_mut(dest) {
            Some((left, by)) if *left > 0 => {
                *left -= 1;
                Some(*by)
            }
            _ => None,
        }
    };
    if let Some(wait) = wait {
        tokio::time::sleep(wait).await;
    }
}
