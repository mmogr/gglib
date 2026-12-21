//! Tests for what a finished group is registered as.

use std::path::PathBuf;

use gglib_core::ports::huggingface::fake_hub::commit_of;
use gglib_core::ports::{ResolvedFile, STAND_IN_REPO};

use gglib_core::download::CompletionKind;

use super::*;
use crate::executor::Seen;
use crate::manager::shard_group_tracker::ShardGroupTracker;
use crate::manager::swap::LandedFile;
use crate::queue::ShardGroupId;

fn dir() -> PathBuf {
    PathBuf::from("models").join("owner_zeta-GGUF")
}

fn job(file: &str) -> CompletedJob {
    CompletedJob {
        file: LandedFile::in_place(dir().join(file)),
        repo_id: "owner/zeta-GGUF".to_string(),
        variant_label: Some("Q8_0".to_owned()),
    }
}

/// The download `files` were resolved as, its repository tagged `tags`.
fn resolution(files: Vec<ResolvedFile>, tags: &[&str]) -> Resolution {
    Resolution {
        label: "Q8_0".to_owned(),
        files,
        is_sharded: false,
        tags: tags.iter().map(ToString::to_string).collect(),
    }
}

/// A group of `shards` weights files and, when asked, a projector whose name
/// sorts before every one of them.
fn group(shards: &[&str], with_projector: bool) -> Vec<ResolvedFile> {
    let weights = shards
        .iter()
        .map(|name| ResolvedFile::stand_in(*name, 1_000));
    let projector =
        with_projector.then(|| ResolvedFile::stand_in_projector("mmproj-F16.gguf", 300));
    weights.chain(projector).collect()
}

/// The group, complete, as the tracker hands it over.
fn complete(shards: &[&str], with_projector: bool) -> GroupComplete {
    let entries = group(shards, with_projector);
    let first = job(shards[0]);
    GroupComplete {
        files: entries
            .iter()
            .map(|file| LandedFile::in_place(dir().join(&file.path)))
            .collect(),
        metadata: GroupMetadata::of(&first, &resolution(entries, &[])),
    }
}

const THREE: [&str; 3] = [
    "zeta.Q8_0-00001-of-00003.gguf",
    "zeta.Q8_0-00002-of-00003.gguf",
    "zeta.Q8_0-00003-of-00003.gguf",
];

// ── The completed download ───────────────────────────────────────────────

#[test]
fn one_weights_file_and_a_projector_are_an_unsharded_model() {
    let download = complete(&["zeta.Q8_0.gguf"], true).into_completed_download();

    assert_eq!(download.primary_path, dir().join("zeta.Q8_0.gguf"));
    assert_eq!(download.projector_path, Some(dir().join("mmproj-F16.gguf")));
    assert!(!download.is_sharded);
    assert_eq!(download.file_paths, None);
    assert_eq!(shard_count(&download), 1);
    assert_eq!(download.all_paths.len(), 2);
    assert_eq!(download.hf_file_entries.len(), 2, "a row for every file");
}

#[test]
fn three_shards_and_a_projector_are_three_shards() {
    let download = complete(&THREE, true).into_completed_download();

    assert_eq!(download.primary_path, dir().join(THREE[0]));
    assert_eq!(download.projector_path, Some(dir().join("mmproj-F16.gguf")));
    assert!(download.is_sharded);
    let shards: Vec<_> = THREE.iter().map(|name| dir().join(name)).collect();
    assert_eq!(download.file_paths, Some(shards));
    assert_eq!(shard_count(&download), 3);
    assert_eq!(download.all_paths.len(), 4);
}

#[test]
fn a_group_without_a_projector_has_none() {
    let download = complete(&["zeta.Q8_0.gguf"], false).into_completed_download();

    assert_eq!(download.projector_path, None);
    assert_eq!(download.primary_path, dir().join("zeta.Q8_0.gguf"));
    assert!(!download.is_sharded);
}

#[test]
fn the_tags_and_identity_are_carried_over() {
    let entries = group(&["zeta.Q8_0.gguf"], true);
    let download = GroupComplete {
        files: entries
            .iter()
            .map(|file| LandedFile::in_place(dir().join(&file.path)))
            .collect(),
        metadata: GroupMetadata::of(&job("zeta.Q8_0.gguf"), &resolution(entries, &["vision"])),
    }
    .into_completed_download();

    assert_eq!(download.hf_tags, ["vision"]);
    assert_eq!(download.repo_id, "owner/zeta-GGUF");
    assert_eq!(download.commit_sha, commit_of(STAND_IN_REPO));
    assert_eq!(download.variant_label.as_deref(), Some("Q8_0"));
}

/// One weights file, a projector and two companions from their own folders:
/// the weights alone are the model's files, and the projector and each
/// companion, with its role, are handed over apart.
#[test]
fn a_companion_is_handed_over_apart_and_is_not_a_shard() {
    let vae = PathBuf::from("models")
        .join("unsloth_FLUX.1-schnell")
        .join("ae.safetensors");
    let t5 = PathBuf::from("models")
        .join("comfyanonymous_flux_text_encoders")
        .join("t5xxl_fp16.safetensors");
    let entries = vec![
        ResolvedFile::stand_in("zeta.Q8_0.gguf", 1_000),
        ResolvedFile::stand_in_projector("mmproj-F16.gguf", 300),
        ResolvedFile::stand_in_companion(
            ComponentRole::Vae,
            "unsloth/FLUX.1-schnell",
            "ae.safetensors",
            10,
        ),
        ResolvedFile::stand_in_companion(
            ComponentRole::T5xxl,
            "comfyanonymous/flux_text_encoders",
            "t5xxl_fp16.safetensors",
            10,
        ),
    ];
    let complete = GroupComplete {
        files: [
            dir().join("zeta.Q8_0.gguf"),
            dir().join("mmproj-F16.gguf"),
            vae.clone(),
            t5.clone(),
        ]
        .map(LandedFile::in_place)
        .to_vec(),
        metadata: GroupMetadata::of(&job("zeta.Q8_0.gguf"), &resolution(entries, &[])),
    };

    let download = complete.into_completed_download();

    assert_eq!(download.primary_path, dir().join("zeta.Q8_0.gguf"));
    assert!(!download.is_sharded, "a companion is not a shard");
    assert_eq!(download.file_paths, None);
    assert_eq!(shard_count(&download), 1);
    assert_eq!(download.projector_path, Some(dir().join("mmproj-F16.gguf")));
    assert_eq!(
        download.components,
        [(ComponentRole::Vae, vae), (ComponentRole::T5xxl, t5)]
    );
    assert_eq!(download.all_paths.len(), 4);
    assert_eq!(download.hf_file_entries.len(), 4, "a row for every file");
}

/// The roles linked are named after the rest of the message, and each
/// companion not linked is named with why; a download that brought none is
/// announced as it was.
#[test]
fn the_companions_linked_and_refused_are_announced() {
    let message = with_companions(
        "Downloaded model to m.gguf".to_string(),
        &[ComponentRole::Vae, ComponentRole::ClipL],
        &["t.safetensors is not a t5xxl for this model: expected a T5".to_string()],
    );

    assert_eq!(
        message,
        "Downloaded model to m.gguf. Linked its components: vae, clip_l. A component was not \
         linked: t.safetensors is not a t5xxl for this model: expected a T5"
    );
    assert_eq!(
        with_companions("Downloaded model to m.gguf".to_string(), &[], &[]),
        "Downloaded model to m.gguf"
    );
}

/// The roles named linked are those whose link is to the very file the
/// download brought; a link the model keeps to another file is not one.
#[test]
fn a_kept_link_to_another_file_is_not_named_linked() {
    let vae = PathBuf::from("models/unsloth_FLUX.1-schnell/ae.safetensors");
    let clip = PathBuf::from("models/comfyanonymous_flux_text_encoders/clip_l.safetensors");
    let mut download = complete(&["zeta.Q8_0.gguf"], false).into_completed_download();
    download.components = vec![
        (ComponentRole::Vae, vae.clone()),
        (ComponentRole::ClipL, clip),
    ];
    let mut new = gglib_core::domain::NewModel::new(
        "zeta".to_string(),
        dir().join("zeta.Q8_0.gguf"),
        Some(1.0),
        chrono::Utc::now(),
    );
    new.components = vec![
        gglib_core::domain::ModelComponent {
            role: ComponentRole::Vae,
            path: vae,
        },
        gglib_core::domain::ModelComponent {
            role: ComponentRole::ClipL,
            path: PathBuf::from("elsewhere/clip_l.safetensors"),
        },
    ];

    let linked = linked_components(&download, &Model::stored(1, &new));

    assert_eq!(linked, [ComponentRole::Vae]);
}

// ── One identity for every file of a group ───────────────────────────────

/// The projector's own job names the projector as its file. The metadata it
/// computes is still the weights', so the tracker sees one group.
#[test]
fn the_projectors_job_computes_the_metadata_of_the_weights() {
    let entries = group(&["zeta.Q8_0.gguf"], true);

    let from_weights = GroupMetadata::of(&job("zeta.Q8_0.gguf"), &resolution(entries.clone(), &[]));
    let from_projector = GroupMetadata::of(&job("mmproj-F16.gguf"), &resolution(entries, &[]));

    assert_eq!(from_weights, from_projector);
}

#[test]
fn a_group_is_complete_at_every_file_the_projector_included() {
    let with = GroupMetadata::of(&job(THREE[0]), &resolution(group(&THREE, true), &[]));
    let without = GroupMetadata::of(&job(THREE[0]), &resolution(group(&THREE, false), &[]));

    assert_eq!(with.expected_files(), 4);
    assert_eq!(without.expected_files(), 3);
}

/// The whole path: each file's job reports to the tracker, the projector
/// last or first, and the group completes once with the weights primary.
#[test]
fn the_tracker_completes_a_group_whose_projector_finished_first() {
    let entries = group(&["zeta.Q8_0.gguf"], true);
    let group_id = ShardGroupId::new("owner/zeta-GGUF:Q8_0:0");
    let mut tracker = ShardGroupTracker::new();

    let projector_job = job("mmproj-F16.gguf");
    let metadata = GroupMetadata::of(&projector_job, &resolution(entries.clone(), &[]));
    let after_projector = tracker.on_shard_done(
        &group_id,
        1,
        projector_job.file,
        metadata.expected_files(),
        &metadata,
    );
    assert!(after_projector.is_none(), "the weights are still to come");

    let weights_job = job("zeta.Q8_0.gguf");
    let metadata = GroupMetadata::of(&weights_job, &resolution(entries, &[]));
    let done = tracker
        .on_shard_done(
            &group_id,
            0,
            weights_job.file,
            metadata.expected_files(),
            &metadata,
        )
        .expect("both files are on disk");

    let download = done.into_completed_download();
    assert_eq!(download.primary_path, dir().join("zeta.Q8_0.gguf"));
    assert_eq!(download.projector_path, Some(dir().join("mmproj-F16.gguf")));
}

// ── The completion message ───────────────────────────────────────────────

#[test]
fn the_message_counts_the_weights_shards_and_names_the_projector() {
    let download = complete(&THREE, true).into_completed_download();

    let message = completion_message(&download, None, None);

    assert!(message.starts_with("Downloaded 3 shards to "), "{message}");
    assert!(
        message.ends_with(", with its projector mmproj-F16.gguf"),
        "{message}"
    );
}

#[test]
fn the_message_of_one_weights_file_and_a_projector_says_model() {
    let download = complete(&["zeta.Q8_0.gguf"], true).into_completed_download();

    let message = completion_message(&download, None, None);

    assert!(message.starts_with("Downloaded model to "), "{message}");
    assert!(!message.contains("shards"), "{message}");
}

#[test]
fn the_message_reports_a_projector_that_was_not_linked() {
    let download = complete(&["zeta.Q8_0.gguf"], true).into_completed_download();

    let message = completion_message(&download, None, Some("it holds weights"));

    assert!(
        message.ends_with(". Its projector mmproj-F16.gguf was not linked: it holds weights"),
        "{message}"
    );
}

#[test]
fn the_message_without_a_projector_is_the_download_alone() {
    let download = complete(&["zeta.Q8_0.gguf"], false).into_completed_download();

    assert_eq!(
        completion_message(&download, None, None),
        format!(
            "Downloaded model to {}",
            dir().join("zeta.Q8_0.gguf").display()
        )
    );
}

#[test]
fn the_message_names_weights_the_reader_refused_and_gives_its_reason() {
    let download = complete(&["zeta.Q8_0.gguf"], false).into_completed_download();

    assert_eq!(
        completion_message(&download, Some("Invalid GGUF format: no magic"), None),
        format!(
            "Downloaded model to {}. zeta.Q8_0.gguf was added without its details: \
             Invalid GGUF format: no magic",
            dir().join("zeta.Q8_0.gguf").display()
        )
    );
}

/// The refused weights are the last thing said, after the projector, linked
/// or not. Of a sharded model they are the first shard, the file that was
/// read.
#[test]
fn the_message_reports_refused_weights_after_what_it_says_of_the_projector() {
    let download = complete(&THREE, true).into_completed_download();
    let unread = format!(". {} was added without its details: no magic", THREE[0]);

    let linked = completion_message(&download, Some("no magic"), None);
    let unlinked = completion_message(&download, Some("no magic"), Some("it holds weights"));

    assert!(
        linked.ends_with(&format!(", with its projector mmproj-F16.gguf{unread}")),
        "{linked}"
    );
    assert!(
        unlinked.ends_with(&format!(
            ". Its projector mmproj-F16.gguf was not linked: it holds weights{unread}"
        )),
        "{unlinked}"
    );
}

// ── An update's message ──────────────────────────────────────────────────

/// An update is announced by what it did with its files, the counts that are
/// not zero, and one that fetched nothing is counted as already present.
#[test]
fn an_update_says_what_it_did_with_its_files() {
    let cases = [
        ((2, 0, 0), "2 files downloaded"),
        ((1, 2, 1), "1 file downloaded, 2 already matched, 1 removed"),
        (
            (0, 3, 0),
            "Nothing to download: every file is as it should be",
        ),
        (
            (0, 3, 2),
            "Nothing to download: every file is as it should be; 2 old files removed",
        ),
    ];
    for ((fetched, matched, removed), said) in cases {
        let counts = UpdateCounts {
            fetched,
            matched,
            removed,
            ..UpdateCounts::default()
        };
        assert_eq!(update_line(&counts), said);
    }
}

/// What an update could not do is said after its counts: a projector it did
/// not link, and an old file it could not delete, by name.
#[test]
fn an_update_says_what_it_could_not_do() {
    let download = complete(&["zeta.Q8_0.gguf"], true).into_completed_download();
    let new = gglib_core::NewModel::new(
        "zeta".to_owned(),
        download.primary_path.clone(),
        None,
        chrono::Utc::now(),
    );
    let registered = RegisteredDownload {
        model: Model::stored(1, &new),
        metadata_refusal: None,
        projector_refusal: Some("the model keeps its link to /mine.gguf".to_owned()),
        component_refusals: Vec::new(),
    };
    let counts = |fetched| UpdateCounts {
        fetched,
        not_removed: vec!["/models/old.gguf could not be deleted: denied".to_owned()],
        ..UpdateCounts::default()
    };

    let some = updated(&download, &registered, &counts(1));
    let none = updated(&download, &registered, &counts(0));

    let DownloadOutcome::Completed {
        message: Some(message),
    } = some.outcome
    else {
        panic!("completed: {some:?}");
    };
    assert_eq!(
        message,
        "1 file downloaded. Its projector mmproj-F16.gguf was not linked: the model keeps its \
         link to /mine.gguf. /models/old.gguf could not be deleted: denied"
    );
    assert_eq!(some.kind, CompletionKind::Downloaded);
    assert_eq!(none.kind, CompletionKind::AlreadyPresent);
}

/// A component kept for being as it was recorded is recorded as it was, not
/// as the Hub lists it.
#[test]
fn a_component_kept_as_recorded_keeps_its_record() {
    let recorded = gglib_core::ports::RecordedBytes {
        size: 7,
        sha256: "7".repeat(64),
    };
    let vae = ResolvedFile {
        recorded: Some(recorded.clone()),
        ..ResolvedFile::stand_in_companion(ComponentRole::Vae, "o/vae", "ae.safetensors", 10)
    };
    let entries = vec![ResolvedFile::stand_in("zeta.Q8_0.gguf", 1_000), vae];
    let landed = |vae: Landed| GroupComplete {
        files: vec![
            LandedFile::in_place("zeta.Q8_0.gguf"),
            LandedFile {
                path: PathBuf::from("ae.safetensors"),
                landed: vae,
            },
        ],
        metadata: GroupMetadata::of(&job("zeta.Q8_0.gguf"), &resolution(entries.clone(), &[])),
    };

    let seen = Seen::at(&dir());
    let kept = landed(Landed::AsRecorded(seen)).into_completed_download();
    let fetched = landed(Landed::Adopted(seen)).into_completed_download();

    let sha256 = |download: &CompletedDownload| download.hf_file_entries[1].sha256.clone();
    assert_eq!(sha256(&kept), recorded.sha256);
    assert_eq!(kept.hf_file_entries[1].size, 7);
    assert_eq!(sha256(&fetched), entries[1].sha256);
}
