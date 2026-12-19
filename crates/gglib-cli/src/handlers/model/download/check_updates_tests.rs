//! What `gglib model check-updates` prints of a check.

use gglib_core::ports::huggingface::fake_hub::sha256_hex;
use gglib_core::services::update_check;
use gglib_core::services::update_check_fixture as fixture;

use super::check_lines;

/// The model of the shared fixture prints the check's own line, the file
/// that changed, and the command that updates it.
#[test]
fn a_model_with_a_changed_file_prints_the_line_each_file_and_the_command() {
    let snapshot = fixture::hub().repos[0].clone();
    let check = update_check(7, &fixture::records(7), &snapshot, fixture::LABEL).unwrap();

    assert_eq!(
        check_lines(&check),
        [
            format!("  {}", fixture::LINE),
            format!("    changed  {}", fixture::CHANGED),
            "  Use: gglib model upgrade 7 to update".to_owned(),
        ]
    );
}

/// A model up to date prints the line alone.
#[test]
fn a_model_up_to_date_prints_its_line_alone() {
    let snapshot = fixture::hub().repos[0].clone();
    let mut records = fixture::records(7);
    records[1].sha256 = sha256_hex(b"new");
    let check = update_check(7, &records, &snapshot, fixture::LABEL).unwrap();

    assert_eq!(check_lines(&check), ["  Up to date"]);
}
