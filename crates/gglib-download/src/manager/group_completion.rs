//! What a finished download group is registered as.
//!
//! A group is a model's weights followed by the projector fetched with them,
//! and by an image model's companions. Its primary file, its shard list and
//! its shard count are the weights' alone; the projector and the companions
//! are handed over apart, to be linked.

use std::path::{Path, PathBuf};

use gglib_core::domain::{ComponentRole, Model};
use gglib_core::download::DownloadOutcome;
use gglib_core::paths::canonical_model_path;
use gglib_core::ports::{CompletedDownload, RegisteredDownload, Resolution};

use super::ending::Ending;
use super::shard_group_tracker::{GroupComplete, GroupMetadata};
use super::worker::CompletedJob;
use crate::executor::Landed;

impl GroupMetadata {
    /// The identity every file of one group computes: the job's repository
    /// and variant label, and the `download` it is one file of, with its
    /// commit, its tags and its files.
    ///
    /// The commit is the download's own repository's, which an image model's
    /// companion, fetched at its own repository's, does not change. Every
    /// field comes from the download, so the projector's own job answers
    /// the same metadata as the weights'.
    pub(super) fn of(completed: &CompletedJob, download: &Resolution) -> Self {
        Self {
            repo_id: completed.repo_id.clone(),
            commit_sha: download.commit().to_owned(),
            variant_label: completed.variant_label.clone(),
            hf_tags: download.tags.clone(),
            file_entries: download.files.clone(),
        }
    }

    /// How many files the group is complete at: every file queued for it,
    /// the projector and an image model's companions included.
    pub(super) fn expected_files(&self) -> u32 {
        u32::try_from(self.file_entries.len()).unwrap_or(u32::MAX)
    }
}

impl GroupComplete {
    /// The download as the registrar takes it: the weights as the model's
    /// files, and the projector and the companions apart.
    pub(super) fn into_completed_download(self) -> CompletedDownload {
        let mut entries = self.metadata.file_entries;
        for (entry, file) in entries.iter_mut().zip(&self.files) {
            // A file kept for being as it was recorded is recorded so again.
            if let (Landed::AsRecorded(_), Some(recorded)) = (&file.landed, &entry.recorded) {
                entry.size = recorded.size;
                entry.sha256.clone_from(&recorded.sha256);
            }
        }
        let mut weights = Vec::new();
        let mut projectors = Vec::new();
        let mut components = Vec::new();
        let all_paths: Vec<PathBuf> = self.files.into_iter().map(|file| file.path).collect();
        for (index, path) in all_paths.iter().cloned().enumerate() {
            match entries.get(index) {
                Some(entry) if entry.role.is_projector() => projectors.push(path),
                Some(entry) => match entry.component {
                    Some(role) => components.push((role, path)),
                    None => weights.push(path),
                },
                None => weights.push(path),
            }
        }
        let primary_path = weights
            .first()
            .cloned()
            .expect("GroupComplete should have at least one weights path");

        CompletedDownload {
            primary_path,
            projector_path: projectors.into_iter().next(),
            components,
            is_sharded: weights.len() > 1,
            file_paths: (weights.len() > 1).then_some(weights),
            all_paths,
            variant_label: self.metadata.variant_label,
            repo_id: self.metadata.repo_id,
            commit_sha: self.metadata.commit_sha,
            hf_tags: self.metadata.hf_tags,
            hf_file_entries: entries,
        }
    }
}

/// The roles of `download`'s companions that `model`, as registered, links
/// to the very files the download brought, in the group's order.
fn linked_components(download: &CompletedDownload, model: &Model) -> Vec<ComponentRole> {
    download
        .components
        .iter()
        .filter(|(role, path)| {
            let path = canonical_model_path(path).unwrap_or_else(|_| path.clone());
            model
                .components
                .iter()
                .any(|link| link.role == *role && link.path == path)
        })
        .map(|(role, _)| *role)
        .collect()
}

/// How many weights shards `download` is made of.
pub(super) fn shard_count(download: &CompletedDownload) -> usize {
    download.file_paths.as_ref().map_or(1, Vec::len)
}

/// How a download that added a model is announced: what was downloaded and
/// where to, and what became of the files that came with the weights.
pub(super) fn added(
    download: &CompletedDownload,
    registered: &RegisteredDownload,
) -> DownloadOutcome {
    let message = completion_message(
        download,
        registered.metadata_refusal.as_deref(),
        registered.projector_refusal.as_deref(),
    );
    let linked = linked_components(download, &registered.model);
    DownloadOutcome::Completed {
        message: Some(with_companions(
            message,
            &linked,
            &registered.component_refusals,
        )),
    }
}

/// What an update did with its files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct UpdateCounts {
    /// Files fetched and put in place.
    pub fetched: usize,
    /// Files kept, already being what they are to be.
    pub matched: usize,
    /// Old files deleted.
    pub removed: usize,
    /// A sentence for each old file that could not be deleted.
    pub not_removed: Vec<String>,
    /// The file the model had in a folder of its owner's, which it left for
    /// the models directory.
    pub left_at: Option<PathBuf>,
}

/// How an update ended: its files counted ([`update_line`]), and what could
/// not be done. One that fetched nothing is counted as already present.
pub(super) fn updated(
    download: &CompletedDownload,
    registered: &RegisteredDownload,
    counts: &UpdateCounts,
) -> Ending {
    let mut message = update_line(counts);
    if let Some(refusal) = &registered.projector_refusal {
        let name = download.projector_path.as_deref().map(file_name);
        let name = name.unwrap_or_default();
        message = format!("{message}. Its projector {name} was not linked: {refusal}");
    }
    let message = with_metadata_refusal(message, download, registered.metadata_refusal.as_deref());
    let message = with_companions(message, &[], &registered.component_refusals);
    let message = match &counts.left_at {
        Some(old) => format!("{message}. Its old file was left at {}", old.display()),
        None => message,
    };
    let message = counts
        .not_removed
        .iter()
        .fold(message, |message, said| format!("{message}. {said}"));
    if counts.fetched == 0 {
        return Ending::already_present(message);
    }
    DownloadOutcome::Completed {
        message: Some(message),
    }
    .into()
}

/// An update's files as a person reads them: `Nothing to download: every
/// file is as it should be`, or each count that is not zero, the first naming files:
/// `2 files downloaded, 1 already matched, 1 removed`.
fn update_line(counts: &UpdateCounts) -> String {
    let files = |count: usize| if count == 1 { "file" } else { "files" };
    let UpdateCounts {
        fetched,
        matched,
        removed,
        ..
    } = *counts;
    if fetched == 0 {
        let all = "Nothing to download: every file is as it should be";
        return match removed {
            0 => all.to_owned(),
            _ => format!("{all}; {removed} old {} removed", files(removed)),
        };
    }
    let mut line = format!("{fetched} {} downloaded", files(fetched));
    for (count, what) in [(matched, "already matched"), (removed, "removed")] {
        if count > 0 {
            line = format!("{line}, {count} {what}");
        }
    }
    line
}

/// The message a download that added a model is announced with.
///
/// It counts the weights' shards, names the projector that was linked, and
/// says why a projector that came with the weights was not. When the reader
/// refused the weights, it names the file added without its details and
/// gives the reader's reason.
fn completion_message(
    download: &CompletedDownload,
    metadata_refusal: Option<&str>,
    projector_refusal: Option<&str>,
) -> String {
    let what = if download.is_sharded {
        format!("{} shards", shard_count(download))
    } else {
        "model".to_string()
    };
    let downloaded = format!("Downloaded {what} to {}", download.primary_path.display());
    let projector = download.projector_path.as_deref().map(file_name);
    let message = match (projector, projector_refusal) {
        (Some(name), Some(refusal)) => {
            format!("{downloaded}. Its projector {name} was not linked: {refusal}")
        }
        (Some(name), None) => format!("{downloaded}, with its projector {name}"),
        (None, _) => downloaded,
    };
    with_metadata_refusal(message, download, metadata_refusal)
}

/// `message`, and when the reader refused the weights, that they are in the
/// library without their details, and why.
fn with_metadata_refusal(
    message: String,
    download: &CompletedDownload,
    refusal: Option<&str>,
) -> String {
    match refusal {
        Some(refusal) => format!(
            "{message}. {} was added without its details: {refusal}",
            file_name(&download.primary_path)
        ),
        None => message,
    }
}

/// `message` with what became of an image model's companions: the roles
/// linked, `linked`, and why each one that came with it was not, `refusals`.
/// A download that brought none is announced as it was.
fn with_companions(message: String, linked: &[ComponentRole], refusals: &[String]) -> String {
    let message = if linked.is_empty() {
        message
    } else {
        let roles: Vec<&str> = linked.iter().map(|role| role.as_str()).collect();
        format!("{message}. Linked its components: {}", roles.join(", "))
    };
    refusals.iter().fold(message, |message, refusal| {
        format!("{message}. A component was not linked: {refusal}")
    })
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
#[path = "group_completion_tests.rs"]
mod tests;
