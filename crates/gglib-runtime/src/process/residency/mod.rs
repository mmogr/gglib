#![doc = include_str!("README.md")]
mod context;
pub mod explain;
mod explain_args;
mod launch;
mod pin;
mod resident_match;
mod spawned_child;
mod vram;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gglib_core::cache_config::CacheRamSetting;
use gglib_core::domain::{ContextFit, RuntimeKind};
use gglib_core::ports::{
    Admission, AdmitObserver, CatalogError, GenerationTurn, LaunchOverrides, LoadFailure,
    ModelCatalogPort, ModelLaunchSpec, ModelRuntimeError, PinnedSpec, ResidencyObserver,
    RunningTarget,
};
use gglib_core::server_config::{ContextSizeSource, ServerConfigOptions};
use tokio::sync::RwLock;
use tracing::{debug, warn};

use crate::process::RuntimeBinaries;
use crate::process::StopReason;
use crate::process::admission::{
    AdmissionDecision, AdmissionQueue, Candidate, PRIMARY_SLOT, Resident, Ticket, launch_timeout,
};
use crate::process::core::GuiProcessCore;
use crate::process::health::check_http_health;
use context::resolve_launch_opts;
use launch::{LaunchRequest, run as run_launch};
use resident_match::LaunchedAs;

pub use vram::ram_available_for;

/// How often a waiting request re-evaluates its position while nothing wakes it.
///
/// A turn ageing past its quantum is a purely temporal transition: nothing
/// happens to fire an event, the clock simply passes. This is what makes it
/// observable. Short enough to be imperceptible next to a model swap, long
/// enough that a hundred queued requests are not a busy loop.
const POLL_TICK: Duration = Duration::from_millis(250);

/// How long a Stop waits for a render to let go of its image model: the
/// driver's next look at the job (a second away at most) and the kill of
/// `sd-server` that follows.
pub const RENDER_STOP_WAIT: Duration = Duration::from_secs(20);

/// The models resident in VRAM, and the machinery that puts them there.
///
/// Holds the standing launch configuration, the pin, and the
/// [`AdmissionQueue`] that decides who gets a slot. See the
/// [module docs](self) for how one admission is shaped.
pub struct ResidentSet {
    /// Model catalog for resolving model names into launch specifications.
    catalog: Arc<dyn ModelCatalogPort>,
    /// Who is resident, who is waiting, and whose turn it is.
    queue: Arc<AdmissionQueue>,
    /// Standing launch options every spawn starts from. See the
    /// [module docs](self) for how it composes with per-call overrides.
    launch_overrides: ServerConfigOptions,
    /// How to size llama-server's host-RAM prompt cache (`--cache-ram`).
    ///
    /// Not part of [`Self::launch_overrides`] because it is not a flag to pass
    /// through: it is resolved at spawn against live system RAM, the model's
    /// weights and its KV footprint at the launch context size.
    cache_ram: CacheRamSetting,
    /// The one model this set will serve, if pinned.
    ///
    /// `Some(spec)` makes every other model a hard error instead of a swap —
    /// see [`Self::check_pinned`] — and layers the spec's launch overrides onto
    /// [`Self::launch_overrides`] at launch. `None` is the ordinary
    /// auto-swapping proxy.
    ///
    /// Mutable at runtime (behind a lock) rather than fixed at construction:
    /// the daemon owns one long-lived manager, and `gglib serve` pins it over
    /// HTTP for the lifetime of one proxy run.
    pinned: std::sync::RwLock<Option<PinnedSpec>>,
    /// Told of every load and unload once the queue has recorded it, with
    /// no lock held: the daemon's announcement to its clients. See
    /// [`ResidencyObserver`].
    observer: Arc<dyn ResidencyObserver>,
    /// The last load of each model that failed, and when, by catalog id.
    /// The endpoint tells its clients the short form of a failed load; a
    /// caller in this process that made one through it reads the whole
    /// sentence here, for the model it asked for and no other.
    load_failures: std::sync::Mutex<HashMap<u32, (Instant, LoadFailure)>>,
}

/// Removes a ticket from the queue on every exit path.
///
/// The one that matters is the path with no code on it: an abandoned request —
/// a client that hung up, a future that was dropped — must stop holding the
/// front of the queue, or it goes on forcing swaps that nobody is waiting for.
struct QueuedTicket {
    queue: Arc<AdmissionQueue>,
    ticket: Ticket,
}

impl Drop for QueuedTicket {
    fn drop(&mut self) {
        self.queue.abandon(&self.ticket);
    }
}

impl ResidentSet {
    /// Create an auto-swapping resident set with a standing options template.
    pub(super) fn new(
        catalog: Arc<dyn ModelCatalogPort>,
        launch_overrides: ServerConfigOptions,
        cache_ram: CacheRamSetting,
        observer: Arc<dyn ResidencyObserver>,
    ) -> Self {
        Self {
            catalog,
            queue: Arc::new(AdmissionQueue::new()),
            launch_overrides,
            cache_ram,
            pinned: std::sync::RwLock::new(None),
            observer,
            load_failures: std::sync::Mutex::default(),
        }
    }

    /// [`Self::new`] with nobody told of loads and unloads: the tests' way
    /// in, where what is announced is not the question.
    #[cfg(test)]
    pub(super) fn unobserved(
        catalog: Arc<dyn ModelCatalogPort>,
        launch_overrides: ServerConfigOptions,
        cache_ram: CacheRamSetting,
    ) -> Self {
        Self::new(
            catalog,
            launch_overrides,
            cache_ram,
            Arc::new(gglib_core::ports::NoopResidencyObserver),
        )
    }

    /// The admission queue, for callers that only need to read or evict.
    pub(super) fn queue(&self) -> &Arc<AdmissionQueue> {
        &self.queue
    }

    /// Admit a request to a running model, launching or swapping if needed,
    /// with nobody told its place in line: the tests' way in.
    #[cfg(test)]
    pub(super) async fn admit(
        &self,
        core: &Arc<RwLock<GuiProcessCore>>,
        model_name: &str,
        num_ctx: Option<u64>,
        default_ctx: Option<u64>,
        overrides: LaunchOverrides,
    ) -> Result<Admission, ModelRuntimeError> {
        self.admit_observed(core, model_name, num_ctx, default_ctx, overrides, None)
            .await
    }

    /// Admit a request, launching or swapping if needed, telling `observer`
    /// its place in line whenever it waits and that place has changed.
    ///
    /// See the [module docs](self) for why everything model-static is resolved
    /// before the request joins the queue.
    pub(super) async fn admit_observed(
        &self,
        core: &Arc<RwLock<GuiProcessCore>>,
        model_name: &str,
        num_ctx: Option<u64>,
        default_ctx: Option<u64>,
        overrides: LaunchOverrides,
        observer: Option<Arc<dyn AdmitObserver>>,
    ) -> Result<Admission, ModelRuntimeError> {
        // Resolve first, so a pin answers to its model's id as well as its
        // name; then refuse a foreign model before touching the queue, so it
        // neither queues behind the pinned model nor displaces it. A model
        // the catalog does not hold is `ModelNotFound`, pinned or not.
        let spec = self.resolve(model_name).await?;
        self.check_pinned(&spec)?;
        let spec_id = spec.id;
        let admitted = self
            .admit_resolved(core, spec, num_ctx, default_ctx, overrides, observer)
            .await;
        if let Err(ModelRuntimeError::LoadFailed(failure)) = &admitted {
            self.load_failures
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(spec_id, (Instant::now(), (**failure).clone()));
        }
        admitted
    }

    /// The last load of model `model_id` that failed, and when: see
    /// [`ModelRuntimePort::last_load_failure`](gglib_core::ports::ModelRuntimePort::last_load_failure).
    pub(super) fn last_load_failure(&self, model_id: u32) -> Option<(Instant, LoadFailure)> {
        self.load_failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&model_id)
            .cloned()
    }

    /// [`Self::admit_observed`] for the model `spec` resolved to.
    async fn admit_resolved(
        &self,
        core: &Arc<RwLock<GuiProcessCore>>,
        spec: ModelLaunchSpec,
        num_ctx: Option<u64>,
        default_ctx: Option<u64>,
        overrides: LaunchOverrides,
        observer: Option<Arc<dyn AdmitObserver>>,
    ) -> Result<Admission, ModelRuntimeError> {
        let spec_id = spec.id;

        // Everything a launch would lack, before the queue: once `poll`
        // grants a launch it has already forgotten the model it displaces,
        // so this is the last point at which a refusal costs nobody their
        // slot. The launch checks the files again after its stop.
        let (sd_server, engine) = {
            let core = core.read().await;
            (
                core.binary(RuntimeKind::StableDiffusion).to_path_buf(),
                core.binary(spec.runtime()).to_path_buf(),
            )
        };
        launch::launch_files::preflight(&spec, &sd_server).await?;
        // A model already loaded is served by a server that runs: its
        // engine is not asked about.
        let resident = self
            .queue
            .residents()
            .iter()
            .any(|(_, resident)| resident.model_id == spec_id);
        if !resident {
            launch::launch_files::engine_works(&spec, &engine).await?;
        }
        let request = prepare(
            spec,
            &self.template_for(spec_id),
            self.cache_ram,
            num_ctx,
            default_ctx,
            &overrides,
        );
        self.wait_for_slot(core, request, observer).await
    }

    /// The launch gglib would make for `spec` now, without making it: the
    /// resolutions a launch of it runs, over the other models loaded now.
    ///
    /// The engine is the one of `binaries` for the model's runtime: the
    /// binaries the process core launches from.
    ///
    /// No pin check and no preflight: this says what a load would be, and
    /// a file that is missing is the inspector's to name. A pin on this
    /// model layers its overrides as a launch would; a pin on another model
    /// is not consulted.
    ///
    /// # Errors
    ///
    /// As a launch's planning: an image model with no family.
    pub(super) fn plan(
        &self,
        spec: &ModelLaunchSpec,
        binaries: &RuntimeBinaries,
        num_ctx: Option<u64>,
        default_ctx: Option<u64>,
        overrides: &LaunchOverrides,
    ) -> Result<gglib_core::domain::LaunchPlan, ModelRuntimeError> {
        let residents = self.queue.residents();
        // What the plan's verdict on unloading is read against: the primary's
        // resident, whatever it is, and whether this model is already loaded
        // in any slot (then it relaunches in place and displaces nothing).
        let primary = residents
            .iter()
            .find(|(slot, _)| *slot == PRIMARY_SLOT)
            .map(|(_, r)| r.clone());
        let already_resident = residents.iter().any(|(_, r)| r.model_id == spec.id);
        let others = others_for_a_primary_launch(residents, spec.id);
        explain::plan_launch(
            spec.clone(),
            binaries,
            &self.template_for(spec.id),
            self.cache_ram,
            num_ctx,
            default_ctx,
            overrides,
            explain::Loaded {
                primary: primary.as_ref(),
                others: &others,
                already_resident,
            },
        )
    }

    /// The options template a launch of model `id` starts from: the
    /// standing template, with the pin's overrides layered on when the pin
    /// names this model. The pin's are the *output* of the caller's full
    /// cascade (`UnifiedServerConfig::resolved_options`), so letting the
    /// run-wide template win would undo a cascade that has already run.
    fn template_for(&self, id: u32) -> ServerConfigOptions {
        match self.pinned() {
            Some(pin) if pin.id == i64::from(id) => {
                self.launch_overrides.overlay(&pin.launch_overrides)
            }
            _ => self.launch_overrides.clone(),
        }
    }

    /// Resolve a model id or name to its launch specification.
    ///
    /// Ahead of the queue on purpose: a model nobody has should 404 straight
    /// away rather than after waiting out a swap to discover it.
    async fn resolve(&self, model_name: &str) -> Result<ModelLaunchSpec, ModelRuntimeError> {
        self.catalog
            .resolve_for_launch(model_name)
            .await
            .map_err(|e| match e {
                CatalogError::QueryFailed(msg) | CatalogError::Internal(msg) => {
                    ModelRuntimeError::Internal(msg)
                }
            })?
            .ok_or_else(|| ModelRuntimeError::ModelNotFound(model_name.to_owned()))
    }

    /// Queue for a slot, then act on whatever the scheduler decides, telling
    /// `observer` the ticket's place each time it waits at a new one.
    async fn wait_for_slot(
        &self,
        core: &Arc<RwLock<GuiProcessCore>>,
        request: LaunchRequest,
        observer: Option<Arc<dyn AdmitObserver>>,
    ) -> Result<Admission, ModelRuntimeError> {
        let model_id = request.spec.id;
        let model_name = request.spec.name.clone();
        let mut queued = QueuedTicket {
            queue: Arc::clone(&self.queue),
            ticket: self.queue.enqueue(model_id, &model_name),
        };
        let mut told = None;

        loop {
            // Subscribed and enabled *before* the poll below, so a wakeup that
            // fires between deciding to wait and starting to wait is still
            // delivered rather than costing a full `POLL_TICK` for nothing.
            let changed = self.queue.subscribe();
            tokio::pin!(changed);
            changed.as_mut().enable();

            match self
                .queue
                .poll(&queued.ticket, Self::secondary_verdict(&request))
            {
                AdmissionDecision::Serve { slot } => {
                    let launched_as = LaunchedAs {
                        model_id,
                        context: request.context.0,
                        projector: request.spec.projector.as_deref(),
                        components: &request.spec.components,
                    };
                    if let Some(admission) = self.serve(slot, launched_as, core).await? {
                        return Ok(admission);
                    }
                    // The resident turned out to be unusable and has been
                    // evicted; go round again and launch a fresh one — with a
                    // *fresh ticket*. `poll` forgot this one the moment it
                    // granted the serve, and a forgotten ticket is invisible
                    // to the scheduler: it can never be the oldest waiter, so
                    // it can never win a launch, and its only remaining exit
                    // was waiting out the deadline for a 503. A busy server
                    // failing its health check put real requests on exactly
                    // that path.
                    queued.ticket = self.queue.enqueue(model_id, &model_name);
                }
                AdmissionDecision::Launch { slot, evict } => {
                    return self.launch(core, &request, slot, evict).await;
                }
                AdmissionDecision::Wait => {
                    // Outside the queue's lock: the observer is caller code.
                    if let Some(observer) = &observer {
                        let position = self.queue.position(&queued.ticket);
                        if told != Some(position) {
                            told = Some(position);
                            observer.queued(position);
                        }
                    }
                    tokio::select! {
                        () = changed => {}
                        () = tokio::time::sleep(POLL_TICK) => {}
                    }
                }
                AdmissionDecision::Expired => {
                    warn!(
                        model = %model_name,
                        "admission queue made no progress for the whole deadline — surfacing 503"
                    );
                    return Err(ModelRuntimeError::AdmissionTimeout(format!(
                        "the queue made no progress while '{model_name}' waited — \
                         no launch running, no reply streaming or finishing"
                    )));
                }
            }
        }
    }

    /// Whether this request's model may co-reside in the second slot.
    ///
    /// Judged against a free-VRAM reading taken now rather than at enqueue
    /// time: the primary model may have finished loading since the request
    /// queued, and a decision made against the earlier figure would be about a
    /// machine that no longer exists. Re-computed on every poll tick, so the
    /// verdict the queue acts on is at most one [`POLL_TICK`] old — on top of
    /// the probe's own short-lived cache.
    ///
    /// Computed *before* [`AdmissionQueue::poll`] takes the queue's lock,
    /// necessarily: the probe can block (it may fork `nvidia-smi`), and no
    /// caller code may run inside the queue's critical section — a callback
    /// that re-enters the queue from under its own lock deadlocks the daemon
    /// ([#721](https://github.com/mmogr/gglib/issues/721)).
    ///
    /// An image model is judged by its files and its family's margin against
    /// the free reading alone, with no ceiling, and placed by the queue's
    /// image rules ([`Candidate::image`]). The reading is taken with any
    /// other image model still loaded, so it does not count what that one
    /// gives back; the queue adds that model's weights back before it swaps
    /// the request into its slot.
    fn secondary_verdict(request: &LaunchRequest) -> Candidate {
        let candidate = match request.spec.runtime() {
            RuntimeKind::StableDiffusion => {
                Candidate::image(vram::image_slot_decision(&request.spec))
            }
            RuntimeKind::Llama => {
                let kv_types = crate::llama::args::resolve_kv_cache_types(
                    request.opts.cache_type_k,
                    request.opts.cache_type_v,
                );
                Candidate::llama(vram::secondary_slot_decision(
                    &request.spec,
                    kv_types,
                    request.context.0,
                ))
            }
        };
        if !candidate.secondary.is_grant() {
            debug!(
                model = %request.spec.name,
                verdict = candidate.secondary.label(),
                "second resident slot refused"
            );
        }
        candidate
    }

    /// Serve from a model already resident in `slot`.
    ///
    /// Returns `None` when the resident cannot serve this request after all —
    /// it was launched with a different context size or projector, or it has
    /// stopped answering its health check. Each of these evicts it, so the
    /// caller's next pass launches a fresh instance.
    async fn serve<'a>(
        &self,
        slot: usize,
        request: impl Into<LaunchedAs<'a>>,
        core: &Arc<RwLock<GuiProcessCore>>,
    ) -> Result<Option<Admission>, ModelRuntimeError> {
        // `poll` has already counted this request against the slot, so the
        // lease must be claimed here even on the reject paths — dropping it is
        // what balances the count.
        let lease = self.queue.claim(slot);
        let Some(resident) = self.queue.slot(slot) else {
            return Ok(None);
        };

        if resident_match::launched_differently(&resident, request) {
            drop(lease);
            self.recycle(slot, core, StopReason::Replaced).await;
            return Ok(None);
        }

        if !check_http_health(resident.port, resident.runtime).await {
            warn!(
                model_id = %resident.model_id,
                port = %resident.port,
                "resident model failed health check; recycling degraded instance"
            );
            drop(lease);
            self.recycle(slot, core, StopReason::Unhealthy).await;
            return Ok(None);
        }

        debug!(
            model_id = %resident.model_id,
            model_name = %resident.model_name,
            port = %resident.port,
            context = %resident.context_size,
            slot = %slot,
            "Model already resident"
        );

        let mut target = RunningTarget::local(
            resident.port,
            resident.model_id,
            resident.model_name.clone(),
            resident.context_size,
            false, // already resident — not a fresh spawn
        )
        .with_slot_restore_supported(resident.slot_restore_supported)
        .with_model_sampling(resident.model_sampling)
        .with_cache_ram_health(resident.cache_ram_health)
        .with_runtime(resident.runtime);

        // Reused verbatim rather than re-narrated: this instance was launched
        // with whatever the stored narration says, and re-resolving now against
        // current settings would describe a launch that never happened.
        if let Some(narration) = resident.narration.clone() {
            target = target.with_narration(narration);
        }

        Ok(Some(Admission { target, lease }))
    }

    /// Drive one launch, detached from this request's future.
    ///
    /// `tokio::spawn` rather than an inline `await` so a client that
    /// disconnects mid-launch cannot abort a startup other requests are waiting
    /// on. Dropping the returned `JoinHandle` does not cancel the task, so the
    /// launch completes and records itself either way.
    async fn launch(
        &self,
        core: &Arc<RwLock<GuiProcessCore>>,
        request: &LaunchRequest,
        slot: usize,
        evict: Option<u32>,
    ) -> Result<Admission, ModelRuntimeError> {
        let core = Arc::clone(core);
        let queue = Arc::clone(&self.queue);
        // Along for one purpose: recording the fresh spawn's template-caps
        // observation on the model row once it is health-ready (ADR 0007).
        let catalog = Arc::clone(&self.catalog);
        let observer = Arc::clone(&self.observer);
        let launch_request = LaunchRequest {
            slot,
            evict,
            // A co-resident model gets no prompt cache of its own; the primary
            // is where reuse actually pays.
            cache_ram: if slot == PRIMARY_SLOT {
                request.cache_ram
            } else {
                vram::secondary_cache_ram()
            },
            // The rest is carried through, not re-derived (the budget below
            // reads the same `health_deadline_secs` the launch waits on), and
            // by struct update, so a field added later cannot be left behind.
            ..request.clone()
        };

        // Sized to this model, not to a constant, and read from the same field
        // the launch itself waits on: a flat budget here would cut that wait
        // short — dropping the future mid-await, which skips the cleanup that
        // stops the child and leaks it.
        let budget = launch_timeout(Duration::from_secs(launch_request.health_deadline_secs));

        let handle = tokio::spawn(async move {
            tokio::time::timeout(
                budget,
                run_launch(core, Arc::clone(&queue), catalog, observer, launch_request),
            )
            .await
            .unwrap_or_else(|_| {
                // The launch overran its budget. Free the slot explicitly:
                // the future was dropped mid-flight, so nothing inside it
                // will do so.
                queue.launch_failed(slot);
                Err(ModelRuntimeError::Internal(
                    "model startup exceeded its deadline".to_string(),
                ))
            })
        });

        match handle.await {
            Ok(Ok((target, lease))) => Ok(Admission { target, lease }),
            Ok(Err(e)) => Err(e),
            Err(join_error) => {
                // The task panicked, so its own cleanup never ran.
                self.queue.launch_failed(slot);
                Err(ModelRuntimeError::Internal(format!(
                    "model startup task failed: {join_error}"
                )))
            }
        }
    }

    /// Stop and forget whatever is in `slot`, `why` as the log says.
    pub(super) async fn recycle(
        &self,
        slot: usize,
        core: &Arc<RwLock<GuiProcessCore>>,
        why: StopReason,
    ) {
        if let Some(previous) = self.queue.evict(slot) {
            // Told before the kill, so a watcher stops looking at the server
            // before it goes.
            self.observer.unloaded(previous.model_id);
            let mut core_w = core.write().await;
            if let Err(e) = core_w.kill(previous.model_id, why).await {
                warn!(error = %e, "Failed to stop resident model cleanly, continuing");
            }
        }
    }

    /// The primary slot's resident, projected as a routing target.
    pub(super) fn current_model(&self) -> Option<RunningTarget> {
        self.queue.primary().map(target_of)
    }

    /// Stop model `model_id` in whichever slot holds it; `false` when no
    /// slot does.
    ///
    /// An image model a render holds is never emptied under the render: the
    /// render is asked to stop, and this waits, up to
    /// [`RENDER_STOP_WAIT`], until it has let go, by retiring its model
    /// itself when it was drawing (`ProcessManager::retire_render`).
    ///
    /// # Errors
    ///
    /// `Internal` when the process could not be stopped, or when a render
    /// still held the model after [`RENDER_STOP_WAIT`]; the render stays
    /// asked, and stops when its driver next reads its job.
    pub(super) async fn stop_model(
        &self,
        model_id: u32,
        core: &Arc<RwLock<GuiProcessCore>>,
    ) -> Result<bool, ModelRuntimeError> {
        let asked = self.stop_its_render(model_id).await?;
        let Some((_slot, previous)) = self.queue.evict_model(model_id) else {
            // A render that was drawing retired the model itself.
            return Ok(asked);
        };
        // Told before the kill, as a recycle tells it.
        self.observer.unloaded(previous.model_id);
        let mut core_w = core.write().await;
        core_w
            .kill(previous.model_id, StopReason::Asked)
            .await
            .map_err(|e| ModelRuntimeError::Internal(e.to_string()))?;
        Ok(true)
    }

    /// Ask any render on model `model_id` to stop, and wait until none
    /// holds it; whether one did.
    async fn stop_its_render(&self, model_id: u32) -> Result<bool, ModelRuntimeError> {
        let deadline = tokio::time::Instant::now() + RENDER_STOP_WAIT;
        let mut asked = false;
        loop {
            // Subscribed before asking, so the render letting go is not missed.
            let changed = self.queue.subscribe();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if !self.queue.ask_render_stop(model_id) {
                return Ok(asked);
            }
            asked = true;
            if tokio::time::Instant::now() >= deadline {
                return Err(ModelRuntimeError::Internal(
                    "the image model is drawing and has not stopped yet; it stops when its \
                     render next reports"
                        .to_owned(),
                ));
            }
            tokio::select! {
                () = changed => {}
                () = tokio::time::sleep(POLL_TICK) => {}
            }
        }
    }

    /// Stop the primary resident, if there is one.
    ///
    /// By its id, through [`Self::stop_model`]: an image model that swapped
    /// into the primary slot and is drawing is asked to stop and waited for,
    /// as a Stop that names it is, and its slot is never emptied under its
    /// render. Every caller waits that out (a benchmark's stop, the proxy's
    /// cache clear and its restart of a dead server).
    ///
    /// # Errors
    ///
    /// As [`Self::stop_model`]: the process could not be stopped, or a
    /// render still held the model after [`RENDER_STOP_WAIT`].
    pub(super) async fn stop_primary(
        &self,
        core: &Arc<RwLock<GuiProcessCore>>,
    ) -> Result<(), ModelRuntimeError> {
        if let Some(primary) = self.queue.primary() {
            self.stop_model(primary.model_id, core).await?;
        }
        Ok(())
    }

    /// Retire a render's model once its process was killed, emptying its
    /// slot only while the slot still holds it
    /// ([`AdmissionQueue::retire_render`]), and announce the unload when it
    /// did. After the kill, of necessity: whether the slot was still the
    /// render's is known only once it is emptied.
    pub(super) async fn retire_render(
        &self,
        turn: GenerationTurn,
        model_id: u32,
        kill: impl Future<Output = ()>,
    ) -> Option<Resident> {
        let retired = self.queue.retire_render(turn, model_id, kill).await;
        if let Some(resident) = &retired {
            self.observer.unloaded(resident.model_id);
        }
        retired
    }
}

/// What a launch of `spec` resolves before it joins the queue, from the
/// options `template` and this request's overrides: the options, the
/// context and the rung that chose it, and the fit the context was sized
/// by. The slot and the eviction are still the queue's to decide. One
/// function for the launch and for the plan of one, so the two cannot
/// disagree.
///
/// The fit is `None` for an image model, which has no context. With
/// `GGLIB_DISABLE_CONTEXT_FIT` set nothing was fitted: its figures say
/// nothing, and the request is marked (`fit_off`) so the launch's narration
/// carries no fit.
fn prepare(
    spec: ModelLaunchSpec,
    template: &ServerConfigOptions,
    cache_ram: CacheRamSetting,
    num_ctx: Option<u64>,
    default_ctx: Option<u64>,
    overrides: &LaunchOverrides,
) -> LaunchRequest {
    // `enabled`, not "is the variable present": every other switch reads
    // truthiness through this helper, and `active()` — what the daemon
    // reports as in effect — filters by the same call.
    let fit_on = !gglib_core::debug_switches::enabled("GGLIB_DISABLE_CONTEXT_FIT");
    prepare_with(
        fit_on.then(crate::system::fit_memory),
        spec,
        template,
        cache_ram,
        num_ctx,
        default_ctx,
        overrides,
    )
}

/// [`prepare`], told the memory the context is fitted against, or `None`
/// with the fit switched off, rather than reading the switch and the
/// machine, so every answer can be tested on any machine.
fn prepare_with(
    fit_memory: Option<crate::system::FitMemory>,
    spec: ModelLaunchSpec,
    template: &ServerConfigOptions,
    cache_ram: CacheRamSetting,
    num_ctx: Option<u64>,
    default_ctx: Option<u64>,
    overrides: &LaunchOverrides,
) -> LaunchRequest {
    let health_deadline_secs = crate::process::health::launch_deadline_secs(spec.file_size_bytes);
    let cache_ram = overrides.cache_ram.unwrap_or(cache_ram);

    // An image model has no context to fit or resolve, and sd-server
    // reads none of llama-server's options: it is placed by its files
    // and its family's margin (`secondary_verdict`), and launched with
    // the recipe.
    if spec.runtime() == RuntimeKind::StableDiffusion {
        return LaunchRequest {
            spec,
            opts: ServerConfigOptions::default(),
            context: (0, ContextSizeSource::BuiltInDefault),
            slot: PRIMARY_SLOT, // replaced by the queue's decision
            evict: None,
            cache_ram,
            health_deadline_secs,
            fit: None,
            fit_off: false,
        };
    }

    // What this machine could serve for this model, if nobody has said
    // otherwise. Ranks below an explicit request, a per-model default and
    // a global setting the user actually chose — and above the built-in
    // floor, which is what you serve when you know nothing.
    //
    // KV types come from the *overlaid* options, in the same precedence the
    // launch will use (`over` wins). Reading the template first would size
    // the fit against one KV type and launch with another — and a
    // q8_0/f16 disagreement is a factor of two on the cache being
    // budgeted.
    let overlaid = template.overlay(&overrides.options);
    let kv_types =
        crate::llama::args::resolve_kv_cache_types(overlaid.cache_type_k, overlaid.cache_type_v);

    // `explain_fit` is the one seam: the reserved budget first, then the
    // undivided device, the same two budgets `gglib model explain` shows.
    // Reserving room for a co-resident is worth a rung, not the whole
    // feature: on a small card a large model can fail to fit at all once
    // the reservation is taken, and that is exactly the machine where a
    // full-ceiling secondary could never have loaded anyway. Known
    // consequence, deliberate: the served context is non-monotonic in
    // device size.
    let fit = fit_memory.map(|memory| {
        let (fitted, inputs) = explain::explain_fit_against(
            memory,
            spec.context_length,
            Some(spec.file_size_bytes),
            spec.kv_shape,
            kv_types.k,
            kv_types.v,
        );
        // The two constants behind this are judgement calls, and the only
        // way they stop being guesses is if the numbers they produced are
        // visible when somebody looks.
        debug!(
            model = %spec.name,
            budget_bytes = ?inputs.budget_bytes,
            weights_bytes = ?inputs.weights_bytes,
            kv = ?inputs.kv,
            trained_ctx = ?inputs.trained_ctx,
            unsnapped = ?inputs.unsnapped,
            fitted = ?fitted,
            "context fit"
        );
        (fitted, inputs)
    });
    let fitted_ctx = fit.and_then(|(fitted, _)| fitted);

    // Resolved once, here, before anything else runs. This is the single
    // source of truth for "what context is this launch/reuse decision
    // about" — read by the resident-match test, every log line, the
    // tracked `Resident`, and the `RunningTarget` returned to the proxy.
    let (opts, resolved_ctx, ctx_source) = resolve_launch_opts(
        template,
        &overrides.options,
        num_ctx,
        default_ctx,
        fitted_ctx,
        spec.server_defaults.as_ref(),
    );

    // Switched off, a plan still shows what it would serve at, its figures
    // unknown. The narration of a launch must not: it would say this
    // machine could not be read, when nothing tried to read it.
    let fit_off = fit.is_none();
    let (fitted, inputs) = fit.unwrap_or_default();
    LaunchRequest {
        spec,
        opts,
        context: (resolved_ctx, ctx_source),
        slot: PRIMARY_SLOT, // replaced by the queue's decision
        evict: None,
        cache_ram,
        health_deadline_secs,
        fit: Some(ContextFit::new(resolved_ctx, ctx_source, fitted, &inputs)),
        fit_off,
    }
}

/// The residents a plan of model `planned` sizes its RAM cache after.
///
/// Planned as a launch into the primary slot, so the other slots' residents
/// count, as `launch` counts them with `request.slot`: a model in the
/// primary now would be the one displaced. The planned model itself never
/// counts: resident, it would be served from its own slot, not launched
/// beside itself.
fn others_for_a_primary_launch(residents: Vec<(usize, Resident)>, planned: u32) -> Vec<Resident> {
    residents
        .into_iter()
        .filter(|(slot, r)| *slot != PRIMARY_SLOT && r.model_id != planned)
        .map(|(_, r)| r)
        .collect()
}

/// Project a resident onto the routing type callers outside this crate speak.
fn target_of(resident: Resident) -> RunningTarget {
    RunningTarget::local(
        resident.port,
        resident.model_id,
        resident.model_name,
        resident.context_size,
        false,
    )
    .with_slot_restore_supported(resident.slot_restore_supported)
    .with_model_sampling(resident.model_sampling)
    .with_cache_ram_health(resident.cache_ram_health)
    .with_runtime(resident.runtime)
}

#[cfg(test)]
#[path = "announce_tests.rs"]
mod announce_tests;
#[cfg(test)]
#[path = "launch_sd_draw_tests.rs"]
mod launch_sd_draw_tests;
#[cfg(test)]
#[path = "launch_sd_tests.rs"]
mod launch_sd_tests;
#[cfg(test)]
#[path = "load_failure_tests.rs"]
mod load_failure_tests;
#[cfg(test)]
#[path = "machine_fit_tests.rs"]
mod machine_fit_tests;
#[cfg(test)]
#[path = "observe_tests.rs"]
mod observe_tests;
#[cfg(test)]
#[path = "plan_tests.rs"]
mod plan_tests;
#[cfg(test)]
#[path = "residency_tests.rs"]
pub(in crate::process) mod residency_tests;
#[cfg(test)]
#[path = "serve_tests.rs"]
mod serve_tests;
#[cfg(test)]
#[path = "stop_model_tests.rs"]
mod stop_model_tests;
#[cfg(test)]
#[path = "suggestion_fit_tests.rs"]
mod suggestion_fit_tests;
