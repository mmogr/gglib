//! `sd-server`'s command line, from an [`SdServerConfig`], its family's
//! recipe and its variant's sampling.
//!
//! Pure: nothing is spawned or read, so each variant's whole argv is pinned
//! by a golden in `args_tests.rs`. The flags are stable-diffusion.cpp's own,
//! as `sd-server --help` lists them at the pinned release; a flag given at
//! launch becomes the default for every request the server answers.

use std::ffi::OsString;

use gglib_core::domain::{ComponentRole, Placement};

use super::config::SdServerConfig;

/// One argument of the launch: a flag and, where it takes one, its value.
pub(crate) struct Token {
    pub flag: String,
    pub value: Option<OsString>,
}

/// The arguments `sd-server` is started with, in this order: the main file
/// (`--diffusion-model` for a diffusion-only file, `-m` for an all-in-one
/// checkpoint), each component in role order (`--vae`, `--clip_l`,
/// `--t5xxl`, `--llm`) whatever order it was given in, the loopback address
/// and `port`, then the variant's steps, guidance scale and sampler (the
/// variant read from the main file's name, [`ImageFamily::sampling`]), its
/// `--sigmas` preset and its `--linear-scale` when it has them,
/// `--flash-attn` with the recipe's mode, `--conv-direct off`,
/// `--disable-image-metadata` and `--no-media-view`. The first two are
/// given though stable-diffusion.cpp defaults them to `auto`: that default
/// came with master-995, and no recipe has drawn with it. The third keeps
/// sd-server from writing the generation program into each picture, which
/// at master-1141 holds the full paths of the model's files. The last
/// turns off the route that serves files from `input`, `output` and
/// `assets` under sd-server's working directory: a picture is read from
/// its job's answer, so nothing calls that route.
///
/// The one list the spawn and `gglib model explain` both read, so the
/// command a plan shows is the command a launch runs.
///
/// [`ImageFamily::sampling`]: gglib_core::domain::ImageFamily::sampling
pub(crate) fn sd_server_tokens(
    config: &SdServerConfig,
    port: impl std::fmt::Display,
) -> Vec<Token> {
    let recipe = config.family.recipe();
    let file_name = config.model_path.file_name().unwrap_or_default();
    let sampling = config.family.sampling(&file_name.to_string_lossy());
    let mut tokens: Vec<Token> = Vec::new();
    let mut flag = |name: &str, value: OsString| {
        tokens.push(Token {
            flag: name.to_owned(),
            value: Some(value),
        });
    };

    let main_flag = match recipe.placement {
        Placement::DiffusionOnly => "--diffusion-model",
        Placement::AllInOne => "-m",
    };
    flag(main_flag, config.model_path.clone().into_os_string());

    for role in ComponentRole::ALL {
        for component in config.components.iter().filter(|c| c.role == role) {
            flag(
                &format!("--{}", role.as_str()),
                component.path.clone().into_os_string(),
            );
        }
    }

    flag("--listen-ip", "127.0.0.1".into());
    flag("--listen-port", port.to_string().into());
    flag("--steps", sampling.steps.to_string().into());
    flag("--cfg-scale", sampling.cfg.to_string().into());
    flag("--sampling-method", sampling.sampler.into());
    if let Some(sigmas) = sampling.sigmas {
        flag("--sigmas", sigmas.into());
    }
    if let Some(scale) = sampling.linear_scale {
        flag("--linear-scale", scale.to_string().into());
    }
    flag("--flash-attn", recipe.flash_attention.mode().into());
    flag("--conv-direct", "off".into());
    for bare in ["--disable-image-metadata", "--no-media-view"] {
        tokens.push(Token {
            flag: bare.to_owned(),
            value: None,
        });
    }
    tokens
}

/// [`sd_server_tokens`] as the command line the spawn runs.
pub(crate) fn sd_server_args(
    config: &SdServerConfig,
    port: impl std::fmt::Display,
) -> Vec<OsString> {
    sd_server_tokens(config, port)
        .into_iter()
        .flat_map(|token| std::iter::once(OsString::from(token.flag)).chain(token.value))
        .collect()
}
