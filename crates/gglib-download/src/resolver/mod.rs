#![doc = include_str!("README.md")]
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;

use gglib_core::domain::{ComponentRole, ComponentSpec, LibraryModel, ModelFile, ModelFileRole};
use gglib_core::download::{DownloadError, GgufFileRole};
use gglib_core::paths::repository_dir;
use gglib_core::ports::huggingface::{
    Companion, DownloadGroup, LabelMismatch, companions_among, download_group, image_companions,
    match_variant, no_sha256_refusal, repository_projector, variant_role,
};
use gglib_core::ports::{
    GgufParserPort, HfClientPort, HfFileInfo, HfQuantInfo, Listing, QuantizationResolver,
    RecordedBytes, RepoSnapshot, Resolution, ResolvedFile,
};
use gglib_core::services::same_file;

/// Resolver that uses the `HuggingFace` client port.
#[derive(Clone)]
pub(crate) struct HfQuantizationResolver {
    hf_client: Arc<dyn HfClientPort>,
    /// Reads the heads of the repository's files, to know its projector and
    /// an image model.
    head_reader: Arc<dyn GgufParserPort>,
}

impl HfQuantizationResolver {
    /// Create a new resolver with the given HF client, which reads the head
    /// of the weights with `parser` and brings an image model's companions.
    pub(crate) fn new(hf_client: Arc<dyn HfClientPort>, parser: Arc<dyn GgufParserPort>) -> Self {
        Self {
            hf_client,
            head_reader: parser,
        }
    }
}

/// The variant of `variants` (listed for `repo_id` at `revision`) that
/// `request` names for a download.
///
/// That is the one [`match_variant`] reads it as naming. Where several
/// labels hold the request, the role of each of those variants is read
/// through `resolver` ([`QuantizationResolver::role_of`]), and a draft, a
/// helper or a projector is set aside: when exactly one model is left, the
/// request names it (`Q4_K_M` names `UD-Q4_K_M` beside the draft
/// `dflash-X-Q4_K_M`). No role is read for a request that names one
/// variant, or none.
///
/// # Errors
///
/// What `role_of` answers when a role cannot be read, as for the Hub's rate
/// limit: what the variants are was not read, and none is guessed. The
/// inner result is the match's: [`LabelMismatch::None`], or
/// [`LabelMismatch::Ambiguous`] with every label that holds the request
/// when no model, or more than one, is among them.
pub(crate) async fn requested_variant<'a>(
    resolver: &dyn QuantizationResolver,
    repo_id: &str,
    revision: &str,
    variants: &'a [HfQuantInfo],
    request: &str,
) -> Result<Result<&'a HfQuantInfo, LabelMismatch>, DownloadError> {
    let labels = match match_variant(variants, request) {
        Err(LabelMismatch::Ambiguous(labels)) => labels,
        matched => return Ok(matched),
    };
    let mut models = Vec::new();
    for variant in variants.iter().filter(|v| labels.contains(&v.label)) {
        if resolver
            .role_of(repo_id, revision, variant)
            .await?
            .is_weights()
        {
            models.push(variant);
        }
    }
    Ok(match models.as_slice() {
        [model] => Ok(model),
        _ => Err(LabelMismatch::Ambiguous(labels)),
    })
}

/// `file` of `repo` at `commit`, as a download fetches it, in `role` or
/// as an image model's companion in `component`.
///
/// # Errors
///
/// The sentence a file chosen for a download is refused with when the Hub
/// gives no SHA-256 for it: its bytes could not be checked.
fn resolved(
    file: HfFileInfo,
    role: GgufFileRole,
    component: Option<ComponentRole>,
    repo: &str,
    commit: &str,
) -> Result<ResolvedFile, DownloadError> {
    let Some(sha256) = file.sha256 else {
        return Err(DownloadError::resolution_failed(no_sha256_refusal(
            &file.path, repo,
        )));
    };
    Ok(ResolvedFile {
        path: file.path,
        role,
        component,
        size: file.size,
        sha256,
        repo: repo.to_owned(),
        commit: commit.to_owned(),
        folder: None,
        recorded: None,
    })
}

impl HfQuantizationResolver {
    /// What `repo_id` holds, asked of the Hub once.
    ///
    /// # Errors
    ///
    /// The Hub's own, in its class ([`DownloadError::class`]).
    pub(crate) async fn snapshot(&self, repo_id: &str) -> Result<RepoSnapshot, DownloadError> {
        Ok(self.hf_client.snapshot(repo_id).await?)
    }

    /// The files a first download of `variant` of `snapshot`'s repository
    /// brings: its weights, the repository's projector and an image model's
    /// companions.
    ///
    /// Every file chosen comes with its size and SHA-256, and one the Hub
    /// gives no SHA-256 for refuses the whole resolution before anything is
    /// queued.
    pub(crate) async fn resolve_new(
        &self,
        snapshot: &RepoSnapshot,
        variant: &HfQuantInfo,
    ) -> Result<Resolution, DownloadError> {
        let group = download_group(
            self.hf_client.as_ref(),
            self.head_reader.as_ref(),
            snapshot,
            variant,
        )
        .await?;
        let Some(first) = group.weights.first() else {
            return Err(no_files(snapshot, variant));
        };

        // An image model's family, from the head of its first weights file,
        // and the companions its recipe draws with, each from its own
        // repository. Anything else has none.
        let image = image_companions(
            self.hf_client.as_ref(),
            self.head_reader.as_ref(),
            snapshot.model_id(),
            &snapshot.commit,
            &first.path,
        )
        .await?;
        let companions = image.map_or_else(Vec::new, |(_, companions)| companions);
        let companions = companions
            .into_iter()
            .map(companion)
            .collect::<Result<_, _>>()?;
        resolution(snapshot, variant, group, companions)
    }

    /// The files an update of `held` brings, `variant` of `snapshot`'s
    /// repository being the one it is of now.
    ///
    /// They are the variant's weights; the projector its record names while
    /// the repository has it, with no header read, and otherwise the one a
    /// first download takes; and, of an image model's recipe, each component
    /// a download brought and each one the model has none of
    /// ([`wanted_components`]), from the repository the recipe names. Every
    /// file goes where the model has it: its own files in the folder its
    /// download made ([`LibraryModel::own_folder`]), when that is on disk,
    /// and a component at the path of its record, with the bytes recorded,
    /// which keep it whatever the Hub lists now. A component it has none of
    /// goes where a first download puts it.
    pub(crate) async fn resolve_update(
        &self,
        snapshot: &RepoSnapshot,
        variant: &HfQuantInfo,
        held: &LibraryModel,
    ) -> Result<Resolution, DownloadError> {
        let recorded = held
            .records
            .iter()
            .filter(|record| record.role == ModelFileRole::Projector)
            .find_map(|record| snapshot.file(&record.file_path));
        let projector = if let Some(file) = recorded {
            Some(file.clone())
        } else {
            let (client, parser) = (self.hf_client.as_ref(), self.head_reader.as_ref());
            repository_projector(client, parser, snapshot).await?
        };
        let group = DownloadGroup {
            weights: snapshot.files_of(variant),
            projector,
        };
        if group.weights.is_empty() {
            return Err(no_files(snapshot, variant));
        }

        let wanted = wanted_components(held);
        let specs = wanted.iter().map(|(spec, _)| *spec);
        let found = companions_among(self.hf_client.as_ref(), specs).await?;
        let mut companions = Vec::new();
        for (found, (spec, record)) in found.into_iter().zip(&wanted) {
            let mut file = companion(found)?;
            if let Some(record) = record {
                file.folder = folder_above(Path::new(&record.file_path), spec.path);
                file.recorded = Some(RecordedBytes {
                    size: record.size,
                    sha256: record.sha256.clone(),
                });
            }
            companions.push(file);
        }

        let mut resolution = resolution(snapshot, variant, group, companions)?;
        let folder = held.own_folder().map(|folder| folder.path().to_path_buf());
        if let Some(folder) = folder.filter(|folder| folder.is_dir()) {
            for file in resolution
                .files
                .iter_mut()
                .filter(|f| f.component.is_none())
            {
                file.folder = Some(folder.clone());
            }
        }
        Ok(resolution)
    }
}

/// Each component of `held`'s recipe an update brings: one a download brought
/// and the model still uses, with its record, and one in a role the model
/// has no file in, with none.
///
/// The record is of the path in its own repository's folder a download puts
/// the component at. A role linked to any other file was linked by hand, and
/// is left alone.
fn wanted_components(held: &LibraryModel) -> Vec<(&'static ComponentSpec, Option<&ModelFile>)> {
    let Some(family) = held.model.image_family else {
        return Vec::new();
    };
    let record_of = |spec: &ComponentSpec| {
        let place = repository_dir(Path::new(""), spec.repo).join(spec.path);
        held.records.iter().find(|record| {
            record.role == ModelFileRole::Component(spec.role)
                && Path::new(&record.file_path).ends_with(&place)
        })
    };
    let linked = |spec: &ComponentSpec| {
        let links = held.model.components.iter();
        links
            .filter(|link| link.role == spec.role)
            .map(|link| link.path.as_path())
            .next()
    };
    let specs = family.recipe().components.iter();
    specs
        .filter_map(|spec| match (linked(spec), record_of(spec)) {
            (None, record) => Some((spec, record)),
            (Some(link), Some(record))
                if same_file(link, Path::new(&record.file_path)) == Some(true) =>
            {
                Some((spec, Some(record)))
            }
            (Some(_), _) => None,
        })
        .collect()
}

/// The folder `file` is in when it is at `path` there.
fn folder_above(file: &Path, path: &str) -> Option<PathBuf> {
    let depth = Path::new(path).components().count();
    file.ancestors().nth(depth).map(Path::to_path_buf)
}

/// The refusal of a variant no file of which is in the repository.
fn no_files(snapshot: &RepoSnapshot, variant: &HfQuantInfo) -> DownloadError {
    DownloadError::not_found(format!(
        "No files found for variant {} in {}",
        variant.label,
        snapshot.model_id()
    ))
}

/// An image model's companion as a file of a download.
fn companion(found: Companion) -> Result<ResolvedFile, DownloadError> {
    let Companion {
        role,
        repo,
        commit,
        file,
    } = found;
    resolved(file, GgufFileRole::Weights, Some(role), &repo, &commit)
}

/// `group`, `variant`'s files in `snapshot`, and `companions` as one
/// download: the weights first, so its first file is always a weights file,
/// then the projector, then the companions. Each is at the commit of the
/// repository it is fetched from.
fn resolution(
    snapshot: &RepoSnapshot,
    variant: &HfQuantInfo,
    group: DownloadGroup,
    companions: Vec<ResolvedFile>,
) -> Result<Resolution, DownloadError> {
    // Only the weights are shards.
    let is_sharded =
        group.weights.len() > 1 || group.weights.iter().any(|f| f.path.contains("-00001-of-"));
    let own = |file, role| resolved(file, role, None, snapshot.model_id(), &snapshot.commit);
    let mut files = Vec::new();
    for file in group.weights {
        files.push(own(file, GgufFileRole::Weights)?);
    }
    if let Some(file) = group.projector {
        files.push(own(file, GgufFileRole::Projector)?);
    }
    files.extend(companions);
    Ok(Resolution {
        label: variant.label.clone(),
        files,
        is_sharded,
        tags: snapshot.info.tags.clone(),
    })
}

#[async_trait]
impl QuantizationResolver for HfQuantizationResolver {
    async fn list_available(&self, repo_id: &str) -> Result<Listing, DownloadError> {
        let snapshot = self.snapshot(repo_id).await?;
        Ok(Listing {
            variants: snapshot.variants(),
            commit: snapshot.commit,
        })
    }

    /// Read from the head of the variant's first file.
    async fn role_of(
        &self,
        repo_id: &str,
        revision: &str,
        variant: &HfQuantInfo,
    ) -> Result<GgufFileRole, DownloadError> {
        Ok(variant_role(
            self.hf_client.as_ref(),
            self.head_reader.as_ref(),
            repo_id,
            revision,
            variant,
        )
        .await?)
    }
}

#[cfg(test)]
impl HfQuantizationResolver {
    /// A first download of the variant `label` names.
    pub(crate) async fn resolve(
        &self,
        repo_id: &str,
        label: &str,
    ) -> Result<Resolution, DownloadError> {
        let snapshot = self.snapshot(repo_id).await?;
        let variants = snapshot.variants();
        let variant = requested_variant(self, repo_id, &snapshot.commit, &variants, label)
            .await?
            .map_err(|mismatch| DownloadError::not_found(format!("{mismatch:?}")))?;
        self.resolve_new(&snapshot, variant).await
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod request_tests;

#[cfg(test)]
mod snapshot_tests;
