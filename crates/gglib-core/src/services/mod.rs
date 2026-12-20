#![doc = include_str!("README.md")]
mod app_core;
#[cfg(any(test, feature = "test-utils"))]
mod app_core_fixture;
mod attachments;
mod catalog;
mod chat_export;
mod chat_history;
mod component_choices;
mod drawing;
#[cfg(any(test, feature = "test-utils"))]
pub mod memory_library_fixture;
mod model_components;
mod model_files_on_disk;
mod model_files_removal;
mod model_header_facts;
mod model_import;
mod model_links;
mod model_projector;
mod model_registrar;
mod model_service;
mod model_update_check;
mod model_verification;
mod model_verification_health;
mod model_verification_remote;
mod only_chat_model;
mod projector_choices;
mod secrets;
mod settings_cache;
mod settings_service;
#[cfg(any(test, feature = "test-utils"))]
pub mod update_check_fixture;

pub use app_core::AppCore;
pub use attachments::{AttachmentService, checked_image};
pub use catalog::{
    CatalogPortImpl, first_shard_path, model_to_launch_spec, resident_bytes, total_model_bytes,
    weights_paths,
};
pub use chat_history::{ChangeError, ChatHistoryService};
pub use component_choices::component_choices;
pub use drawing::{drawing_availability, drawing_refusal, image_model_answer, resolve_image_model};
pub use model_files_on_disk::{FileOnDisk, files_on_disk, uses_file};
pub use model_files_removal::{left_behind, remove_empty_folders, used_by_none};
pub use model_header_facts::{HeaderFacts, header_facts};
pub use model_import::{
    HfOrigin, MAX_GENERATION_CONFIG_LOOKUPS, ModelOrigin, build_new_model, fetch_published_sampling,
};
pub use model_links::{LinkError, LinkRole};
pub use model_registrar::ModelRegistrar;
pub use model_service::{ImportMode, ModelService, RetagDiff};
pub use model_update_check::{
    FileChange, FileChangeKind, UpdateCheck, UpdateCheckError, update_check, update_line,
};
pub use model_verification::{
    Damage, ModelVerificationService, OverallHealth, ShardHealth, ShardHealthReport, ShardProgress,
    VerificationProgress, VerificationReport, VerifiedFileKind,
};
pub use model_verification_health::damaged_line;
pub use model_verification_remote::{RepairStarted, missing_after_repair};
pub use projector_choices::projector_choices;
pub use secrets::SecretsService;
pub use settings_cache::{DEFAULT_TTL as SETTINGS_CACHE_TTL, SettingsCache};
pub use settings_service::{SettingsService, TemplateInstall};
