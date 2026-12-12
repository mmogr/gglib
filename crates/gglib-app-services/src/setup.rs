//! Setup wizard operations for GUI backend.
//!
//! Handles first-run system status checks, both engines' status and install
//! (`setup_engines.rs`) and their removal, and the diagnostics bundle.

use std::sync::Arc;

use serde::Serialize;

use gglib_core::domain::RuntimeKind;
use gglib_core::ports::{ModelRuntimePort, SystemProbePort};
use gglib_core::services::AppCore;
use gglib_core::utils::system::SystemMemoryInfo;
use gglib_runtime::engine::{PinStanding, PinState, UninstallOutcome, pin_state};

use crate::error::GuiError;
use crate::settings::{models_directory_info, system_memory};
use crate::types::ModelsDirectoryInfo;

/// Combined setup status returned by the setup-status endpoint.
///
/// Provides everything the frontend wizard needs to render its initial state.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatus {
    /// Whether the setup wizard has been completed previously.
    pub setup_completed: bool,
    /// Whether llama-server binary is installed.
    pub llama_installed: bool,
    /// Where the installed llama.cpp stands against its pinned release:
    /// whether an install has anything to do, and the two releases.
    pub llama_pin: PinState,
    /// The chat model running on llama-server, when one is: an update is not
    /// offered under it. Filled by the daemon, which knows what runs; null
    /// from [`SetupOps::get_status`] itself.
    pub llama_serving: Option<String>,
    /// Whether pre-built binaries can be downloaded for this platform.
    pub llama_can_download: bool,
    /// Platform description for pre-built binaries (e.g., "macOS ARM64 (Metal)").
    pub llama_platform_description: Option<String>,
    /// GPU information.
    pub gpu_info: GpuInfoDto,
    /// Models directory information.
    pub models_directory: ModelsDirectoryInfo,
    /// System memory information.
    pub system_memory: Option<SystemMemoryInfo>,
    /// Why no model is suggested to this machine when the reason is not
    /// that none fits: its GPU's memory could not be read, so a load sizes
    /// nothing to it (`gglib_runtime::system::UNREADABLE_GPU`). Absent
    /// otherwise, and from a hub from before it was said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_suggestion_reason: Option<String>,
}

/// GPU detection results.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a wire type: one flag per GPU backend and Vulkan build package, as the setup wizard shows them"
)]
pub struct GpuInfoDto {
    pub has_metal: bool,
    pub has_nvidia: bool,
    pub has_vulkan: bool,
    pub cuda_version: Option<String>,
    /// The NVIDIA driver's version, absent when no driver answers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nvidia_driver: Option<String>,
    pub vulkan_headers_installed: bool,
    pub vulkan_glslc_installed: bool,
    pub vulkan_spirv_headers_installed: bool,
}

/// Dependencies for setup operations.
pub struct SetupDeps {
    pub core: Arc<AppCore>,
    pub system_probe: Arc<dyn SystemProbePort>,
}

/// Setup operations handler.
pub struct SetupOps {
    deps: SetupDeps,
}

impl SetupOps {
    pub fn new(deps: SetupDeps) -> Self {
        Self { deps }
    }

    /// Get the full setup status for the wizard.
    pub async fn get_status(&self) -> Result<SetupStatus, GuiError> {
        // Check if setup was previously completed
        let settings = self.deps.core.settings().get().await?;
        let mut setup_completed = settings.setup_completed.unwrap_or(false);

        // Check llama installation
        let llama_installed = gglib_runtime::llama::check_llama_installed();
        // Paths that cannot be resolved leave nothing to compare.
        let llama_pin = pin_state(RuntimeKind::Llama).unwrap_or(PinState {
            standing: if llama_installed {
                PinStanding::Unknown
            } else {
                PinStanding::Missing
            },
            installed_release: None,
            target_release: None,
            built: None,
            rebuilds: false,
            update_downloads: false,
        });

        // Check prebuilt availability
        let (llama_can_download, llama_platform_description) = {
            use gglib_runtime::llama::{PrebuiltAvailability, check_prebuilt_availability};
            match check_prebuilt_availability() {
                PrebuiltAvailability::Available { description, .. } => (true, Some(description)),
                PrebuiltAvailability::NotAvailable { .. } => (false, None),
            }
        };

        // GPU detection
        let gpu_info_raw = self.deps.system_probe.detect_gpu_info();
        let no_suggestion_reason = gglib_runtime::system::no_suggestion_reason_on(
            gglib_runtime::system::a_gpu_is_present(&gpu_info_raw),
            &self.deps.system_probe.get_system_memory_info(),
        )
        .map(str::to_owned);
        let gpu_info = GpuInfoDto {
            has_metal: gpu_info_raw.has_metal,
            has_nvidia: gpu_info_raw.has_nvidia_gpu,
            has_vulkan: gpu_info_raw.has_vulkan,
            cuda_version: gpu_info_raw.cuda_version,
            nvidia_driver: gpu_info_raw.nvidia_driver,
            vulkan_headers_installed: gpu_info_raw.vulkan_headers,
            vulkan_glslc_installed: gpu_info_raw.vulkan_glslc,
            vulkan_spirv_headers_installed: gpu_info_raw.vulkan_spirv_headers,
        };

        // Models directory. One that cannot be resolved reads as absent, so
        // the wizard still opens.
        let models_directory = models_directory_info().unwrap_or_default();

        // System memory
        let system_memory = system_memory(self.deps.system_probe.as_ref());

        // Auto-complete setup if the system is already functional.
        // This avoids forcing users who build from source (or install via
        // cargo/package manager) through a redundant wizard — llama.cpp and
        // the models directory are already configured by the build/install
        // process, so there is nothing for the wizard to do.
        if !setup_completed
            && llama_installed
            && models_directory.exists
            && models_directory.writable
        {
            setup_completed = true;
            let update = gglib_core::settings::SettingsUpdate {
                setup_completed: Some(Some(true)),
                ..Default::default()
            };
            // Best-effort persist — a failure here must not block the user
            // from reaching the app.
            let _ = self.deps.core.settings().update(update).await;
        }

        Ok(SetupStatus {
            setup_completed,
            llama_installed,
            llama_pin,
            llama_serving: None,
            llama_can_download,
            llama_platform_description,
            gpu_info,
            models_directory,
            system_memory,
            no_suggestion_reason,
        })
    }

    /// Remove what `kind`'s install put in its folder, unless a model runs on
    /// its server.
    pub async fn uninstall(
        &self,
        runtime: &dyn ModelRuntimePort,
        kind: RuntimeKind,
    ) -> Result<UninstallOutcome, GuiError> {
        refuse_while_serving(runtime, kind, "removing").await?;
        tokio::task::spawn_blocking(move || gglib_runtime::engine::uninstall(kind))
            .await
            .map_err(|e| GuiError::Internal(format!("Uninstall task panicked: {e}")))?
            .map_err(|e| GuiError::Internal(e.to_string()))
    }

    /// The model running on `kind`'s server, if one is.
    pub async fn serving(
        &self,
        runtime: &dyn ModelRuntimePort,
        kind: RuntimeKind,
    ) -> Option<String> {
        running_model(runtime, kind).await
    }

    /// A model sized to this machine, from the same shortlist `gglib up` uses
    /// on a first run, as a load on this machine fits it: against the load's
    /// budget for what the probe reads, with the user's
    /// `default-context-size`.
    ///
    /// `None` when nothing fits, or the load has no budget
    /// ([`SetupStatus::no_suggestion_reason`] says which), which is a real
    /// answer rather than an error: a machine too small for the smallest
    /// candidate has to be told so, not handed a recommendation it cannot run.
    pub async fn recommend_model(
        &self,
    ) -> Option<gglib_core::domain::recommendation::Recommendation> {
        let default_ctx = self
            .deps
            .core
            .settings()
            .get()
            .await
            .ok()
            .and_then(|s| s.default_context_size);
        let probe = Arc::clone(&self.deps.system_probe);
        tokio::task::spawn_blocking(move || {
            let gpu_present = gglib_runtime::system::a_gpu_is_present(&probe.detect_gpu_info());
            gglib_runtime::system::recommend_with(
                gpu_present,
                &probe.get_system_memory_info(),
                gglib_runtime::system::launching(default_ctx),
            )
        })
        .await
        .ok()
        .flatten()
    }

    /// Everything the diagnostics panel shows: dependency matrix, resolved
    /// paths, detected acceleration.
    ///
    /// Assembled in one call because they are read together — this is the
    /// "why isn't this working" surface, and someone comparing a missing
    /// dependency against a resolved path should not be watching three
    /// spinners. Individually cheap: no network, and no subprocess beyond the
    /// version probes `dependency_report` already runs.
    pub fn diagnostics(&self) -> Result<Diagnostics, GuiError> {
        let dependencies = self.deps.system_probe.dependency_report();

        let paths = gglib_core::paths::ResolvedPaths::resolve()
            .map_err(|e| GuiError::Internal(format!("Failed to resolve paths: {e}")))?;

        // Detection refuses a Vulkan GPU whose build packages are missing, so
        // callers can surface install hints. That refusal is an answer here,
        // not a failed request.
        let acceleration = match gglib_runtime::llama::detect_optimal_acceleration() {
            Ok(accel) => AccelerationInfo {
                detected: Some(accel.display_name().to_string()),
                detection_error: None,
            },
            Err(e) => AccelerationInfo {
                detected: None,
                detection_error: Some(e.to_string()),
            },
        };

        Ok(Diagnostics {
            dependencies,
            paths,
            acceleration,
        })
    }
}

/// What acceleration a build would use.
///
/// Detection is deliberately fallible — it refuses a Vulkan GPU whose build
/// packages are missing, so callers can surface install hints — so the
/// failure is carried as data rather than failing the whole diagnostics
/// request.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct AccelerationInfo {
    pub detected: Option<String>,
    pub detection_error: Option<String>,
}

/// The system diagnostics bundle — `gglib config check-deps` and `paths`, and
/// the acceleration a build would use, as one value.
#[derive(Debug, Clone)]
pub struct Diagnostics {
    pub dependencies: gglib_core::utils::system::DependencyReport,
    pub paths: gglib_core::paths::ResolvedPaths,
    pub acceleration: AccelerationInfo,
}

#[path = "setup_engines.rs"]
mod engines;
pub use engines::{EngineInstall, EngineStatus};
pub(crate) use engines::{refuse_while_serving, running_model};

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
