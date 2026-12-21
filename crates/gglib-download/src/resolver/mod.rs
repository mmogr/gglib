#![doc = include_str!("README.md")]
use std::sync::Arc;

use async_trait::async_trait;

use gglib_core::domain::ComponentRole;
use gglib_core::download::{DownloadError, GgufFileRole};
use gglib_core::ports::huggingface::{
    LabelMismatch, download_group, image_companions, label_refusal, match_variant,
    no_sha256_refusal, variant_role,
};
use gglib_core::ports::{
    GgufParserPort, HfClientPort, HfFileInfo, HfPortError, HfQuantInfo, Listing,
    QuantizationResolver, RepoSnapshot, Resolution, ResolvedFile,
};

/// Resolver that uses the `HuggingFace` client port.
#[derive(Clone)]
pub(crate) struct HfQuantizationResolver {
    hf_client: Arc<dyn HfClientPort>,
    /// Reads the heads of the repository's files, to know its projector and
    /// an image model.
    head_reader: Arc<dyn GgufParserPort>,
    /// Whether an image model's companions are brought.
    companions: bool,
}

impl HfQuantizationResolver {
    /// Create a new resolver with the given HF client, which reads the head
    /// of the weights with `parser` and brings an image model's companions.
    pub(crate) fn new(hf_client: Arc<dyn HfClientPort>, parser: Arc<dyn GgufParserPort>) -> Self {
        Self {
            hf_client,
            head_reader: parser,
            companions: true,
        }
    }

    /// This resolver, resolving the repository's own files alone: the
    /// weights and the projector, without an image model's companions.
    pub(crate) fn own_files(&self) -> Self {
        Self {
            companions: false,
            ..self.clone()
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
    })
}

impl HfQuantizationResolver {
    /// What `repo_id` holds, asked of the Hub once.
    ///
    /// # Errors
    ///
    /// A repository the Hub does not have is [`DownloadError::NotFound`],
    /// and one it shows only with a token a network error of status 401,
    /// as a refused transfer is: every surface reads each as it reads that.
    async fn snapshot(&self, repo_id: &str) -> Result<RepoSnapshot, DownloadError> {
        self.hf_client.snapshot(repo_id).await.map_err(|e| {
            DownloadError::from_hub(e, |e| match e {
                HfPortError::ModelNotFound { .. } => DownloadError::not_found(format!(
                    "{repo_id} is not a repository on Hugging Face"
                )),
                HfPortError::AuthRequired { .. } => {
                    DownloadError::network_with_status(e.to_string(), 401)
                }
                e => DownloadError::resolution_failed(format!("Failed to list variants: {e}")),
            })
        })
    }
}

#[async_trait]
impl QuantizationResolver for HfQuantizationResolver {
    /// The variant is the one `label` names as a request for a download
    /// does ([`requested_variant`]): where several labels hold it, the one
    /// model among them. The resolution carries its label as the
    /// repository's variants give it.
    ///
    /// The repository is asked for once; every file chosen (the weights,
    /// the projector and an image model's companions) comes with its size
    /// and SHA-256, and a file the Hub gives no SHA-256 for refuses the
    /// whole resolution before anything is queued.
    async fn resolve(&self, repo_id: &str, label: &str) -> Result<Resolution, DownloadError> {
        let snapshot = self.snapshot(repo_id).await?;
        let variants = snapshot.variants();
        let labels: Vec<&str> = variants.iter().map(|v| v.label.as_str()).collect();
        let label = requested_variant(self, repo_id, &snapshot.commit, &variants, label)
            .await?
            .map_err(|mismatch| {
                DownloadError::resolution_failed(label_refusal(repo_id, label, &labels, &mismatch))
            })?
            .label
            .as_str();

        // The weights of this variant, and the projector fetched with them
        // when the repository has one
        let group = download_group(
            self.hf_client.as_ref(),
            self.head_reader.as_ref(),
            &snapshot,
            label,
        )
        .await
        .map_err(|e| {
            DownloadError::from_hub(e, |e| {
                DownloadError::resolution_failed(format!("Failed to get quantization files: {e}"))
            })
        })?;

        if group.weights.is_empty() {
            return Err(DownloadError::resolution_failed(format!(
                "No files found for variant {label} in {repo_id}"
            )));
        }

        // Check if this is a sharded model (multiple parts). Only the weights
        // are shards.
        let is_sharded =
            group.weights.len() > 1 || group.weights.iter().any(|f| f.path.contains("-00001-of-"));

        // An image model's family, from the head of its first weights file,
        // and the companions its recipe draws with, each from its own
        // repository. Anything else has none.
        let image = if self.companions {
            image_companions(
                self.hf_client.as_ref(),
                self.head_reader.as_ref(),
                repo_id,
                &snapshot.commit,
                &group.weights[0].path,
            )
            .await
            .map_err(|e| {
                DownloadError::from_hub(e, |e| {
                    DownloadError::resolution_failed(format!(
                        "Failed to find the image model's companions: {e}"
                    ))
                })
            })?
        } else {
            None
        };
        let companions = image.map_or_else(Vec::new, |(_, companions)| companions);

        // Weights first, so the group's first file is always a weights file;
        // then the projector, then the companions. Each is at the commit of
        // the repository it is fetched from.
        let own = |file: HfFileInfo, role| resolved(file, role, None, repo_id, &snapshot.commit);
        let weights = group
            .weights
            .into_iter()
            .map(|file| own(file, GgufFileRole::Weights));
        let projector = group
            .projector
            .map(|file| own(file, GgufFileRole::Projector));
        let companions = companions.into_iter().map(|companion| {
            resolved(
                companion.file,
                GgufFileRole::Weights,
                Some(companion.role),
                &companion.repo,
                &companion.commit,
            )
        });

        Ok(Resolution {
            label: label.to_owned(),
            files: weights
                .chain(projector)
                .chain(companions)
                .collect::<Result<_, _>>()?,
            is_sharded,
            tags: snapshot.info.tags.clone(),
        })
    }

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
        variant_role(
            self.hf_client.as_ref(),
            self.head_reader.as_ref(),
            repo_id,
            revision,
            variant,
        )
        .await
        .map_err(|e| {
            DownloadError::from_hub(e, |e| {
                DownloadError::resolution_failed(format!("Failed to read the variant's head: {e}"))
            })
        })
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod request_tests;

#[cfg(test)]
mod snapshot_tests;
