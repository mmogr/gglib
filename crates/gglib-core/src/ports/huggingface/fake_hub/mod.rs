#![doc = include_str!("README.md")]

mod port;
mod role_parser;

use std::sync::Mutex;

pub use role_parser::{PROJECTOR_HEAD, RoleParser};

use super::error::HfPortError;
use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use super::client::hub_file_url;
use super::snapshot::RepoSnapshot;
use super::types::{HfFileInfo, HfRepoInfo, HfSearchOptions};
use crate::domain::ImageFamily;

/// A read on from past a file's start: repository, path, revision, first
/// byte and length.
pub type RangeAsked = (String, String, String, u64, u64);

/// Repositories held as snapshots by their id, with the heads of their
/// files. See the module docs.
#[derive(Default)]
pub struct FakeHub {
    /// The repositories it holds, each answered as this snapshot.
    pub repos: Vec<RepoSnapshot>,
    /// The bytes a file's head is read as, by its path in any repository. A
    /// file with none cannot have its head read.
    pub heads: Vec<(String, Vec<u8>)>,
    /// The hits every search answers, as one page.
    pub found: Vec<HfRepoInfo>,
    /// The one address a download fetches every file from, when set; else
    /// each file's own address at its revision under [`Self::served_under`].
    pub served_at: Option<String>,
    /// The root each file's address is under, at its revision, as
    /// [`hub_file_url`] writes it; [`NOWHERE`] when `None`, so a test never
    /// fetches from Hugging Face itself.
    pub served_under: Option<String>,
    /// Every search, and every request for what a repository holds, is
    /// refused for the Hub's rate limit, its API allowance spent for two
    /// minutes.
    pub api_limited: bool,
    /// Every search, every request for what a repository holds and every
    /// head read is answered with this error instead, as by a Hub that
    /// refuses the account.
    pub refusal: Option<fn() -> HfPortError>,
    /// Every head read is refused for the Hub's rate limit, its file
    /// allowance spent for two minutes.
    pub heads_limited: bool,
    /// The files, by path, every head read of which is refused as
    /// [`Self::heads_limited`] refuses them all.
    pub limited_heads: Vec<String>,
    /// What each search asked for, oldest first.
    pub searches: Mutex<Vec<HfSearchOptions>>,
    /// The repository each request for what one holds named, oldest first.
    pub snapshots_asked: Mutex<Vec<String>>,
    /// Each head read asked of it, as repository, path, revision and
    /// length, oldest first.
    pub heads_asked: Mutex<Vec<(String, String, String, u64)>>,
    /// Each read on from past a file's start asked of it, as repository,
    /// path, revision, first byte and length, oldest first.
    pub ranges_asked: Mutex<Vec<RangeAsked>>,
    /// Each `generation_config.json` asked of it, as repository and
    /// revision, oldest first. It holds none.
    pub generation_configs_asked: Mutex<Vec<(String, String)>>,
}

/// A file of a repository with `sha256` as its digest.
#[must_use]
pub fn hub_file(path: &str, size: u64, sha256: &str) -> HfFileInfo {
    HfFileInfo {
        path: path.to_owned(),
        size,
        sha256: Some(sha256.to_owned()),
    }
}

/// A file of a repository the Hub gives no SHA-256 for, as one kept
/// outside LFS.
#[must_use]
pub fn undigested_file(path: &str, size: u64) -> HfFileInfo {
    HfFileInfo {
        path: path.to_owned(),
        size,
        sha256: None,
    }
}

/// The root a [`FakeHub`] serves files under unless a test names one: a
/// loopback address nothing listens on, where a fetch is refused at once.
pub const NOWHERE: &str = "http://127.0.0.1:9";

/// The SHA-256 of `bytes`, as the 64 lowercase hex characters the Hub
/// gives for a file of those bytes.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// A file of a repository holding `bytes`, with their size and SHA-256:
/// the file a test serves those bytes for.
#[must_use]
pub fn served_file(path: &str, bytes: &[u8]) -> HfFileInfo {
    hub_file(path, bytes.len() as u64, &sha256_hex(bytes))
}

/// The SHA-256 [`FakeHub`] gives a file whose bytes no test serves: that
/// of its path, so each file has a digest of its own, shaped as the Hub's.
#[must_use]
pub fn stand_in_sha256(path: &str) -> String {
    sha256_hex(path.as_bytes())
}

/// The commit [`FakeHub`] holds repository `id` at: 40 hex characters, as a
/// git commit is, of its own for each repository.
#[must_use]
pub fn commit_of(id: &str) -> String {
    sha256_hex(format!("commit of {id}").as_bytes())[..40].to_owned()
}

/// The summary [`FakeHub`] holds for repository `id`: its id, name and
/// author, and nothing else.
#[must_use]
pub fn repo_info(id: &str) -> HfRepoInfo {
    HfRepoInfo {
        model_id: id.to_owned(),
        name: crate::repo_short_name(id).to_owned(),
        author: id.split('/').next().map(str::to_owned),
        downloads: 0,
        likes: 0,
        parameters_b: None,
        description: None,
        last_modified: None,
        chat_template: None,
        architecture: None,
        context_length: None,
        tags: Vec::new(),
        file_paths: Vec::new(),
    }
}

impl FakeHub {
    /// A Hub holding one repository, `id`, of `files`.
    #[must_use]
    pub fn repo(id: &str, files: Vec<HfFileInfo>) -> Self {
        Self::default().with_repo(id, files)
    }

    /// This Hub with `files` in repository `id`, which it holds from now
    /// on if it did not.
    #[must_use]
    pub fn with_repo(mut self, id: &str, files: Vec<HfFileInfo>) -> Self {
        self.repo_mut(id).files.extend(files);
        self
    }

    /// This Hub with `file` in repository `id`, whose head is
    /// [`PROJECTOR_HEAD`]: a projector, to [`RoleParser`].
    #[must_use]
    pub fn with_projector(self, id: &str, file: HfFileInfo) -> Self {
        let path = file.path.clone();
        self.with_repo(id, vec![file])
            .with_head(&path, PROJECTOR_HEAD)
    }

    /// This Hub with the file at `path`, in any repository, read as `head`.
    #[must_use]
    pub fn with_head(mut self, path: &str, head: &[u8]) -> Self {
        self.heads.push((path.to_owned(), head.to_vec()));
        self
    }

    /// This Hub with every companion of `family`'s recipe in its own
    /// repository, at the recipe's size, with [`stand_in_sha256`] as its
    /// digest.
    #[must_use]
    pub fn with_companions(self, family: ImageFamily) -> Self {
        family.recipe().components.iter().fold(self, |hub, spec| {
            let file = hub_file(spec.path, spec.size, &stand_in_sha256(spec.path));
            hub.with_repo(spec.repo, vec![file])
        })
    }

    /// This Hub with every search answered with `hits`.
    #[must_use]
    pub fn searching(mut self, hits: Vec<HfRepoInfo>) -> Self {
        self.found = hits;
        self
    }

    /// This Hub with `info` as the summary of the repository it names,
    /// which it holds from now on if it did not.
    #[must_use]
    pub fn with_info(mut self, info: HfRepoInfo) -> Self {
        let id = info.model_id.clone();
        self.repo_mut(&id).info = info;
        self
    }

    /// This Hub with every file's download fetched from `address`.
    #[must_use]
    pub fn served_at(mut self, address: &str) -> Self {
        self.served_at = Some(address.to_owned());
        self
    }

    /// This Hub with each file's download fetched from its address at its
    /// revision under `root`, as [`hub_file_url`] writes it.
    #[must_use]
    pub fn served_under(mut self, root: &str) -> Self {
        self.served_under = Some(root.to_owned());
        self
    }

    /// The address a download of the file at `path` in repository
    /// `model_id` reads its bytes from, at `revision`.
    #[must_use]
    pub fn address_of(&self, model_id: &str, path: &str, revision: &str) -> String {
        self.served_at.clone().unwrap_or_else(|| {
            let root = self.served_under.as_deref().unwrap_or(NOWHERE);
            hub_file_url(root, model_id, path, revision)
        })
    }

    /// This Hub with every head read refused for the rate limit.
    #[must_use]
    pub const fn heads_limited(mut self) -> Self {
        self.heads_limited = true;
        self
    }

    /// This Hub with every search, and every request for what a repository
    /// holds, refused for the rate limit.
    #[must_use]
    pub const fn api_limited(mut self) -> Self {
        self.api_limited = true;
        self
    }

    /// Repository `id`, held from now on if it was not, at
    /// [`commit_of`] with [`repo_info`] and no files.
    pub fn repo_mut(&mut self, id: &str) -> &mut RepoSnapshot {
        let at = if let Some(at) = self.repos.iter().position(|repo| repo.model_id() == id) {
            at
        } else {
            self.repos.push(RepoSnapshot {
                commit: commit_of(id),
                info: repo_info(id),
                files: Vec::new(),
            });
            self.repos.len() - 1
        };
        &mut self.repos[at]
    }

    /// How many times what repository `id` holds was asked for.
    #[must_use]
    pub fn snapshots_of(&self, id: &str) -> usize {
        self.snapshots_asked
            .lock()
            .unwrap()
            .iter()
            .filter(|asked| *asked == id)
            .count()
    }
}
