//! Reading back what a service wrote to its log since it was started.

use std::io::Write as _;

use super::{SAID_LIMIT, log_end, said_since};

/// A log in `dir` that already holds `before`, open for appending, and where
/// it ends.
fn log_holding(dir: &std::path::Path, before: &str) -> (std::path::PathBuf, std::fs::File, u64) {
    let path = dir.join("daemon.log");
    std::fs::write(&path, before).unwrap();
    let file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    let end = log_end(&file);
    (path, file, end)
}

#[test]
fn only_what_was_written_since_is_read_back_trimmed() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut file, from) = log_holding(dir.path(), "an earlier start's words\n");
    assert_eq!(from, 25);

    file.write_all(b"\nError: this library is refused.\n\n")
        .unwrap();

    assert_eq!(said_since(&path, from), "Error: this library is refused.");
}

#[test]
fn a_log_with_nothing_since_said_nothing_and_a_missing_one_too() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _file, from) = log_holding(dir.path(), "an earlier start's words\n");

    assert_eq!(said_since(&path, from), "");
    assert_eq!(said_since(&dir.path().join("no-such.log"), 0), "");
}

/// A long run of lines is read back from its end, from the first whole line
/// within the limit, so the last words are whole.
#[test]
fn a_long_log_is_read_from_a_whole_line_near_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut file, from) = log_holding(dir.path(), "");
    let line = "a line of what the daemon did as it started\n";
    for _ in 0..200 {
        file.write_all(line.as_bytes()).unwrap();
    }
    file.write_all("Error: the last words, é.\n".as_bytes())
        .unwrap();

    let said = said_since(&path, from);

    assert!(said.len() as u64 <= SAID_LIMIT, "{}", said.len());
    assert!(said.starts_with("a line of"), "{said}");
    assert!(said.ends_with("Error: the last words, é."), "{said}");
}
