//! What a fetch counts as still to come.

use super::*;

/// A file of `size` bytes that goes to `name` in `dir`.
fn coming(dir: &Path, name: &str, size: u64) -> (PathBuf, ResolvedFile) {
    (dir.join(name), ResolvedFile::stand_in(name, size))
}

/// The bytes `enough` needs for `files`.
fn needed(files: &[(PathBuf, ResolvedFile)]) -> u64 {
    match enough(&FreeBytes::new(|_| Some(0)), files) {
        Err(DownloadError::NoSpace { needed, free: 0 }) => needed,
        other => panic!("no room: {other:?}"),
    }
}

/// The file at hand counts whole, whatever is at its destination. A later
/// one counts when its destination holds nothing or a file of another size,
/// and not when the file there is as long as it is to be.
#[test]
fn only_what_is_certain_to_be_fetched_is_counted() {
    let dir = tempfile::tempdir().unwrap();
    for (name, len) in [("a", 100), ("b", 200), ("c", 5)] {
        std::fs::write(dir.path().join(name), vec![0; len]).unwrap();
    }
    let files = [
        coming(dir.path(), "a", 100),
        coming(dir.path(), "b", 200),
        coming(dir.path(), "c", 400),
        coming(dir.path(), "d", 800),
    ];

    assert_eq!(needed(&files), 100 + 400 + 800);
}

/// What a part holds of a file is not fetched again.
#[test]
fn a_part_is_taken_off() {
    let dir = tempfile::tempdir().unwrap();
    let files = [coming(dir.path(), "a", 100), coming(dir.path(), "b", 200)];
    for ((dest, file), len) in files.iter().zip([30, 50]) {
        let part = format!("{}.{}.part", dest.display(), &file.sha256[..16]);
        std::fs::write(part, vec![0; len]).unwrap();
    }

    assert_eq!(needed(&files), 70 + 150);
}

/// A component as long as its record says may be kept, though the Hub's is
/// of another size.
#[test]
fn a_component_of_its_recorded_size_is_not_counted() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("vae"), vec![0; 7]).unwrap();
    let (dest, vae) = coming(dir.path(), "vae", 400);
    let vae = ResolvedFile {
        recorded: Some(gglib_core::ports::RecordedBytes {
            size: 7,
            sha256: "0".repeat(64),
        }),
        ..vae
    };

    assert_eq!(needed(&[coming(dir.path(), "a", 100), (dest, vae)]), 100);
}

/// The disk is asked about the nearest folder there is, and one that cannot
/// be read stops nothing.
#[test]
fn the_disk_is_asked_about_a_folder_that_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let there = gglib_core::paths::canonical(dir.path()).unwrap();
    let free = FreeBytes::new(move |path| (path == there).then_some(10));
    let file = coming(&dir.path().join("not/yet"), "a", 11);
    assert!(enough(&free, std::slice::from_ref(&file)).is_err());

    let unknown = FreeBytes::new(|_| None);
    assert!(enough(&unknown, &[file]).is_ok());
}
