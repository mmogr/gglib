# Stable Diffusion

<!-- module-docs:start -->

Installing stable-diffusion.cpp's `sd-server`, the image runtime, reporting
what is installed, its command line, and drawing with it. The decisions are
[ADR 0018](../../../../docs/adr/0018-gglib-draws-with-stable-diffusion-cpp.md).

Everything lives under `.sd/` beside llama.cpp's `.llama/` (paths in
`gglib_core::paths`): `bin/sd-server` and the shared library it loads from
beside itself (`libstable-diffusion.dylib`, `.so`, or `stable-diffusion.dll`),
`sd-config.json`, a source checkout, and `downloads/` while an archive is
unpacked. Uninstalling removes each of those, and `.sd/` once it is empty.

| Folder     | What it holds                                                                 |
|------------|-------------------------------------------------------------------------------|
| `install/` | the pinned release and its platform table, the pre-built install and the source build (`pipeline.rs`), and `SdStatus` |
| `server/`  | `SdServerConfig` and `sd-server`'s argv, starting it, and `SdImageDriver` with its job API, plan and poll loop; the test-only `fake_server.rs` |

## The platform table

Asset names carry the build runner's OS version
(`sd-master-228c707-bin-Darwin-macOS-26.6.2-arm64.zip`), so each platform is
a pattern, and exactly one asset must match it.

| Platform        | Asset pattern                         | Must hold                                  |
|-----------------|---------------------------------------|--------------------------------------------|
| macOS, any arch | `-bin-Darwin-macOS-` … `-arm64.zip`   | `sd-server`, `libstable-diffusion.dylib`   |
| Linux `x86_64`  | `-bin-Linux-` … `-x86_64-vulkan.zip`, or `-x86_64.zip` with no Vulkan runtime (a warning) | `sd-server`, `libstable-diffusion.so` |
| Windows `x86_64`| `-bin-win-cuda12-`, `-bin-win-vulkan-` or `-bin-win-cpu-` … `-x64.zip` by GPU (CUDA for an NVIDIA driver that runs CUDA 12, with no CUDA toolkit needed; the CPU build with a warning), plus the CUDA runtime package for CUDA | `sd-server.exe`, `stable-diffusion.dll` |

The macOS asset is a universal binary named after its arm64 runner, and its
`sd-server` finds the dylib through `@executable_path`. Any other platform
has no asset and builds from source.

A Linux build runs only where glibc is at least the one of the Ubuntu image
upstream built it on. `PINNED_SD_LINUX_GLIBC` is the newest glibc the pinned
release's Linux builds ask for, and moves with the pin. On a system whose
glibc is older (read with `getconf GNU_LIBC_VERSION`, `system/glibc.rs`)
the pinned release has no download: nothing is fetched, the reason names
both versions, and the install is a source build, as on a platform with no
asset. A release `GGLIB_SD_RELEASE` names is not held to the pin's floor,
and neither is a system whose glibc cannot be read; a server that then
cannot start says it was built for a newer system, from the install's own
check. CI reads the installed build and holds the constant to it.

## The command line

`--diffusion-model <file>` for a diffusion-only family (Flux.1, Qwen-Image
2.1, Z-Image, FLUX.3 Image Klein, FLUX.2 klein) or `-m <file>` for an
all-in-one checkpoint (SDXL); each component in role order, `--vae`, `--clip_l`,
`--t5xxl`, `--llm`, whatever order the model lists them in; `--listen-ip
127.0.0.1 --listen-port <port>`; then the variant's `--steps`, `--cfg-scale`
and `--sampling-method`, its `--sigmas` preset and `--linear-scale` when it
has them, and the recipe's `--flash-attn` mode (`on` for Qwen-Image 2.1,
`off,diffusion=on` for Z-Image, FLUX.3 Image Klein and FLUX.2 klein, `off`
for the rest),
`--conv-direct off`, and `--disable-image-metadata`, so a picture carries
only the picture: sd-server writes no prompt, seed or path of a model file
into it, and the copy of them in a job's JSON (`generation_info`) is not
read; and `--no-media-view`, which turns off sd-server's route that serves
files from `input`, `output` and `assets` under its working directory
(`GET /sdcpp/v1/view`): gglib reads a picture from its job's answer and
calls no such route. The variant is read from the main file's name
(`ImageFamily::sampling`): "turbo" in it, in any case, makes a Qwen-Image
2.1 file Turbo (`--sigmas qwen-image-2.1-turbo`, 8 steps, guidance 1) and a
Z-Image file Turbo (8 steps, guidance 1); a Z-Image file without it is base
(28 steps, guidance 5, `--linear-scale 0.000244140625`). FLUX.3 Image Klein
draws at 16 steps, guidance 1, and a Klein file with "base" in its name is
refused before anything queues (`ImageFamily::refusal`). FLUX.2 klein draws
at 4 steps, guidance 1, and a FLUX.2 klein file with "base" in its name is
refused the same way. Flags given at
launch are the defaults for every request. `server/args_tests.rs` pins one
whole argv per variant.

## Launching

The residency launch starts `sd-server` (`process::residency`): it checks
the binary and every component before the queue, places the model by its
files plus its family's compute margin (`Recipe::compute_margin_bytes`, the
1024x1024 VAE decode buffer rounded up: Flux.1 7 GiB, SDXL 8 GiB,
Qwen-Image 2.1 9 GiB, Z-Image 7 GiB, FLUX.3 Image Klein 7 GiB; FLUX.2
klein's 7 GiB is FLUX.3 Image Klein's, the same VAE's, until a run reads
it), spawns
with `server/spawn.rs`, and narrates the build from
`sd-config.json` (`binary_install::recorded_release`).

## Is it up?

`sd-server` has no `/health`. Readiness and the health monitor ask
`/v1/models` instead (`RuntimeKind::health_path`), which answers without the
lock a render holds, and the body must list `sd-cpp-local`: a 200 from any
other server on the port is not sd-server. `server/health_tests.rs` holds a render
open on `server/fake_server.rs`, a test-only stand-in, and probes three times
within the health client's two seconds.

`/v1/models` lists the model before sd-server has read its main file, so a
launch then asks `/sdcpp/v1/capabilities` once: a model whose
`supported_modes` has no `img_gen` (a file cut short, or not an image model)
fails its launch as `model_load_failed`, naming the model, and its server is
stopped. An answer that says neither, or none, is logged and the launch goes
on.

## Drawing

`SdImageDriver` implements core's `ImageGenerationPort`; the service graph
builds one over the daemon's manager. A request names its model, or draws
with the default image model the settings name (refused when it lacks a
file), or else with the only image model that has every file its family
needs: core's `resolve_image_model` (`gglib-core/src/services/drawing.rs`)
is that rule, and a named model that is unknown, chats or lacks a file is
refused, never replaced by the default. The
family's recipe judges its size (1024x1024 by default) and one to four
images, all before anything queues. Then the image model is admitted
(launching sd-server if it is not resident, its place in line reported as
Queued), the render takes its turn on the generation gate with that lease,
and the job goes to `POST /sdcpp/v1/img_gen` with `output_format: png` and
`preview: proj`, since sd-server reports steps only while a preview mode is
on. The job is read every second: Loading until the first step finishes
(about 40 s into a Flux render, measured), then each step as Sampling with
its frame and as progress on the turn, which keeps requests queued behind
the render from expiring, then Decoding after the last step of the last
pass, then the PNGs, their sizes read from the images.
A job that fails while sd-server still loads the model (its
`progress.stage` is `loading`, as for a component it cannot use)
says the image model could not be loaded, in sd-server's words; a failure
at any later stage says the runtime could not draw it.

A request that carries a picture is drawn from it, at the picture's size,
which the family's rule judges like any size. The job carries the picture
as `init_image`, the request's strength, and the variant's steps divided by
the strength, rounded up, because sd-server shortens the schedule by it. A
variant with a sigma preset (Qwen-Image 2.1 Turbo) is sent its own steps
instead: sd-server sets any other count back to the preset's, so its redraw
samples `floor(8 x strength)` of them.
With a mask it carries `mask_image` too and draws again only where the mask
is white; the result is then pasted over the picture, since sd-server does
not hand back the rest as it was: sd-server's pixels on the white, the
picture's own more than 16 pixels from it, a blend between.

A render dropped part way (a run cancelled, Ctrl-C in `gglib draw`, a
client that left) asks sd-server to cancel its job. A job still queued
there, finished or forgotten is over: the turn and the lease go and the
model stays loaded. A job that is drawing answers that it is still
generating and stops at the end of the step it is in, so the render keeps
its turn and asks again each second until the job is over; nothing is
killed and the model stays loaded. A job still not over after `STOP_WAIT`
(15 seconds) is retired through `ProcessManager::retire_render`: its server
stopped, its lease released and slot emptied, then its turn ended, so
whatever waited for the GPU goes, and the next request for the image model
loads it again. So is one whose model a person stops meanwhile, and one
whose cancel fails or is not answered within `CANCEL_WAIT` (5 seconds). The
submission runs in a task of its own, so all of this
holds for a request dropped while its job is being submitted. A request
dropped while it only waits for the model or for its turn leaves the line
and stops nothing. A render with no new step for `IMAGE_STALL` (3 minutes,
from submission) or running past `IMAGE_JOB_DEADLINE` (30 minutes) is
retired the same way. A person's Stop on the model while it draws is not a
bare eviction either: the Stop asks, and the render retires itself the same
way at its next read of the job and answers `image_generation_failed`,
saying only that the model was stopped. `server/job_tests.rs` and
`server/job_leave_tests.rs` drive the driver against a scripted job and a
real admission queue on a paused clock; `server/job_api_tests.rs` reads
every answer the fake's job API scripts.

## The source build

`git clone --depth 1 --branch <tag> --recurse-submodules
--shallow-submodules`, then `cmake -DCMAKE_BUILD_TYPE=Release
-DSD_SERVER_BUILD_FRONTEND=OFF` with `-DSD_METAL=ON`, `-DSD_CUDA=ON` or
`-DSD_VULKAN=ON`, and `cmake --build --target sd-server`. It links
stable-diffusion.cpp statically, so the one binary is the install. The
events are llama.cpp's `BuildEvent`s. The checkout is the one every
product's source build shares (`binary_install::checkout`): one already at
the tag is reused, and any other is replaced by a clone of the tag once
the new build is installed.

macOS installs the release asset: measured on 2026-10-10 against a source
build on the same Flux render, one run each, it sampled in 73.47 s against
the source build's 82.06 s (log-0018).

<!-- module-docs:end -->
