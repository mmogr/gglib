//! The Hub gglib-app-services unit tests list repositories from.

use gglib_core::ports::huggingface::fake_hub::{FakeHub, hub_file};

/// A Hub holding each of `repos`, each with one `Q4_K_M` variant of
/// 2.49 GB whose head is not held and a projector of 7 bytes.
pub(crate) fn listed_hub(repos: &[&str]) -> FakeHub {
    repos.iter().fold(FakeHub::default(), |hub, repo| {
        hub.with_repo(repo, vec![hub_file("Q4_K_M.gguf", 2_491_000_000, "q-oid")])
            .with_projector(repo, hub_file("mmproj-F16.gguf", 7, "p-oid"))
    })
}
