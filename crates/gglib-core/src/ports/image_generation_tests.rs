//! Sizes on the wire, and each refusal's code, status and next step.

use std::time::Duration;

use super::*;
use crate::domain::ImageFamily;

#[test]
fn a_size_reads_and_writes_as_width_x_height() {
    let size: ImageSize = "1024x768".parse().unwrap();
    assert_eq!(
        size,
        ImageSize {
            width: 1024,
            height: 768
        }
    );
    assert_eq!(size.to_string(), "1024x768");
    assert_eq!("512X512".parse::<ImageSize>().unwrap().width, 512);
    for bad in ["1024", "x", "axb", "1024x", "-1x5", ""] {
        let err = bad.parse::<ImageSize>().unwrap_err();
        assert!(err.to_string().contains("WIDTHxHEIGHT"), "{bad}: {err}");
    }
}

#[test]
fn a_new_request_is_one_image_with_every_choice_left_open() {
    let request = ImageRequest::new("a cat");
    assert_eq!(
        (request.model, request.size, request.n, request.seed),
        (None, None, 1, None)
    );
}

/// Every refusal answers the code and status `docs/error-codes.json`
/// publishes for it.
#[test]
fn each_refusal_has_its_code_and_status() {
    let rule = ImageFamily::Flux1.recipe().size;
    let cases: Vec<(ImageError, Option<&str>, u16)> = vec![
        (
            ImageError::NotAnImageModel {
                model: "qwen3".into(),
            },
            Some("not_an_image_model"),
            400,
        ),
        (
            ImageError::Unavailable {
                reason: "no image model".into(),
            },
            Some("drawing_unavailable"),
            400,
        ),
        (
            ImageError::Gate(GateError::Unavailable("cli".into())),
            Some("drawing_unavailable"),
            400,
        ),
        (
            ImageError::InvalidSize {
                width: 7,
                height: 7,
                rule,
            },
            Some("invalid_image_size"),
            400,
        ),
        (
            ImageError::Invalid {
                message: "empty".into(),
            },
            Some("invalid_request"),
            400,
        ),
        (
            ImageError::Gate(GateError::Stalled(Duration::from_mins(3))),
            Some("admission_timeout"),
            503,
        ),
        (
            ImageError::Failed {
                message: "boom".into(),
            },
            Some("image_generation_failed"),
            502,
        ),
        (
            ImageError::Stalled {
                after: Duration::from_mins(3),
            },
            Some("image_render_stalled"),
            504,
        ),
        (
            ImageError::DeadlineExceeded,
            Some("image_render_stalled"),
            504,
        ),
        (
            ImageError::Runtime(ModelRuntimeError::ImageRuntimeNotInstalled),
            None,
            503,
        ),
        (
            ImageError::Refused {
                status: 409,
                code: Some("conflict".into()),
                message: "taken".into(),
            },
            Some("conflict"),
            409,
        ),
    ];
    for (error, code, status) in cases {
        assert_eq!(error.code(), code, "{error:?}");
        assert_eq!(error.http_status(), status, "{error:?}");
    }
}

/// A refusal says what to do next, not only what went wrong.
#[test]
fn each_message_says_what_to_do_next() {
    let rule = ImageFamily::Flux1.recipe().size;
    let size = ImageError::InvalidSize {
        width: 7,
        height: 7,
        rule,
    };
    assert_eq!(
        size.to_string(),
        "7x7 is not a size this model draws: each side a multiple of 64 from 256 to 1536; \
         try 1024x1024"
    );
    let failed = ImageError::Failed {
        message: "generate_image returned no results".into(),
    };
    assert!(failed.to_string().ends_with("or retry"), "{failed}");
    let stalled = ImageError::Stalled {
        after: Duration::from_mins(3),
    };
    assert!(stalled.to_string().contains("180s"), "{stalled}");
    assert!(
        ImageError::NotAnImageModel {
            model: "qwen3".into()
        }
        .to_string()
        .contains("name an image model")
    );
}

/// What another machine is told of a draw the image runtime failed holds
/// none of the runtime's words, and so no path of the machine that drew; a
/// launch that failed says its own remote sentence; a model with a missing
/// file is named, and the file is not; a model not launched in words that
/// are not gglib's own sentence is said not to have loaded; every other
/// refusal is said as it is.
#[test]
fn the_remote_sentence_leaves_out_the_image_runtimes_words() {
    use crate::domain::RuntimeKind;
    use crate::ports::{LoadCause, LoadFailure};

    let words = "cannot load component from '/Users/someone/models/vae.gguf'";
    for failed in [
        ImageError::Failed {
            message: words.to_owned(),
        },
        ImageError::NotLoaded {
            message: words.to_owned(),
        },
    ] {
        assert!(failed.to_string().contains(words), "the whole sentence");
        let said = failed.remote_sentence();
        for kept in ["/Users", "vae.gguf", "cannot load component"] {
            assert!(!said.contains(kept), "{said:?} holds {kept:?}");
        }
        assert!(said.contains("on the hub"), "{said}");
    }

    let launch = LoadFailure {
        model: "z-image".to_owned(),
        runtime: RuntimeKind::StableDiffusion,
        cause: LoadCause::CannotDraw {
            said: Some("tensor 'x' extends beyond /Users/someone/models/z.gguf".to_owned()),
        },
        fitted_context: None,
    };
    let error = ImageError::Runtime(ModelRuntimeError::LoadFailed(Box::new(launch.clone())));
    assert_eq!(error.remote_sentence(), launch.remote_sentence());
    assert!(!error.remote_sentence().contains("/Users"));

    let path = "/Users/someone/models/vae.gguf".to_owned();
    let missing = ImageError::Runtime(ModelRuntimeError::ModelFileNotFound {
        model: "z-image".to_owned(),
        path: path.clone(),
    });
    assert!(missing.to_string().contains(&path), "the whole sentence");
    assert_eq!(
        missing.remote_sentence(),
        "a file of z-image is missing on the hub"
    );

    for not_launched in [
        ModelRuntimeError::SpawnFailed(path.clone()),
        ModelRuntimeError::HealthCheckFailed(path.clone()),
        ModelRuntimeError::Internal(path.clone()),
    ] {
        let error = ImageError::Runtime(not_launched);
        assert!(error.to_string().contains(&path), "the whole sentence");
        assert_eq!(
            error.remote_sentence(),
            "the image model could not be loaded on the hub"
        );
    }

    let rule = ImageFamily::Flux1.recipe().size;
    for as_it_is in [
        ImageError::InvalidSize {
            width: 7,
            height: 7,
            rule,
        },
        ImageError::Unavailable {
            reason: "no image model".to_owned(),
        },
        ImageError::Stopped,
        ImageError::DeadlineExceeded,
        ImageError::Runtime(ModelRuntimeError::ModelNotFound("z-image".to_owned())),
        ImageError::Runtime(ModelRuntimeError::ImageRuntimeNotInstalled),
    ] {
        assert_eq!(as_it_is.remote_sentence(), as_it_is.to_string());
    }
}
