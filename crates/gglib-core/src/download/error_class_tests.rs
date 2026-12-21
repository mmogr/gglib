//! Each error's class, and that a Hub error keeps its class as a download's.

use std::time::Duration;

use super::*;
use crate::hub_limit::HubBucket;

const REPO: &str = "owner/model-GGUF";

#[test]
fn each_download_error_is_of_one_class() {
    let full_disk = std::io::Error::from_raw_os_error(DISK_FULL).to_string();
    let cases = [
        (DownloadError::not_found("x"), ErrorClass::NotFound),
        (DownloadError::not_in_queue("x"), ErrorClass::NotFound),
        (
            DownloadError::token_required(REPO),
            ErrorClass::TokenRequired,
        ),
        (
            DownloadError::network_with_status("kept limiting", 429),
            ErrorClass::RateLimited,
        ),
        (DownloadError::conflict("in use"), ErrorClass::Conflict),
        (DownloadError::already_queued("x"), ErrorClass::Conflict),
        (DownloadError::queue_full(3), ErrorClass::Conflict),
        (DownloadError::Cancelled, ErrorClass::Conflict),
        (DownloadError::no_space(10, 5), ErrorClass::NoSpace),
        (DownloadError::io("write", full_disk), ErrorClass::NoSpace),
        (DownloadError::network("down"), ErrorClass::Network),
        (
            DownloadError::network_with_status("bad gateway", 502),
            ErrorClass::Network,
        ),
        (DownloadError::interrupted(1, 120), ErrorClass::Network),
        (DownloadError::io("write", "denied"), ErrorClass::Internal),
        (
            DownloadError::resolution_failed("no digest"),
            ErrorClass::Internal,
        ),
        (
            DownloadError::integrity_failed("a", "b"),
            ErrorClass::Internal,
        ),
        (DownloadError::other("odd"), ErrorClass::Internal),
    ];
    for (error, class) in cases {
        assert_eq!(error.class(), class, "{error:?}");
    }
}

#[test]
fn a_hub_error_keeps_its_class_as_a_downloads() {
    let model_id = || REPO.to_owned();
    let cases = [
        HfPortError::ModelNotFound {
            model_id: model_id(),
        },
        HfPortError::QuantizationNotFound {
            model_id: model_id(),
            quantization: "Q8_0".to_owned(),
        },
        HfPortError::FileNotFound {
            model_id: model_id(),
            path: "x.gguf".to_owned(),
        },
        HfPortError::AuthRequired {
            model_id: model_id(),
        },
        HfPortError::RateLimited {
            bucket: HubBucket::Api,
            resets_in: Duration::from_secs(10),
        },
        HfPortError::Network {
            message: "down".to_owned(),
        },
        HfPortError::InvalidResponse {
            message: "not JSON".to_owned(),
        },
        HfPortError::InvalidModelId {
            model_id: "foo".to_owned(),
        },
        HfPortError::Configuration {
            message: "no host".to_owned(),
        },
    ];
    for hub in cases {
        let (class, said) = (hub.class(), hub.to_string());
        assert_eq!(DownloadError::from(hub).class(), class, "{said}");
    }
}

/// An answer that cannot be read, and an ID that names nothing, say so: the
/// network is not to blame for either.
#[test]
fn an_unreadable_answer_and_a_malformed_id_are_not_called_network_errors() {
    let unreadable = DownloadError::from(HfPortError::InvalidResponse {
        message: "not JSON".to_owned(),
    });
    let malformed = DownloadError::from(HfPortError::InvalidModelId {
        model_id: "foo".to_owned(),
    });

    assert_eq!(unreadable.to_string(), "Invalid API response: not JSON");
    assert_eq!(malformed.to_string(), "Invalid model ID format: foo");
    assert_eq!(malformed.class(), ErrorClass::Invalid);
}

/// A gated repository is named, with what to do about it, and not as a
/// network failure.
#[test]
fn a_gated_repository_says_where_the_token_goes() {
    let said = "Hugging Face does not show owner/model-GGUF: it is gated or private, or does not \
                exist. Set HF_TOKEN, to a token that may read it, for the command that asks and \
                where gglib's service is started.";
    let hub = HfPortError::AuthRequired {
        model_id: REPO.to_owned(),
    };

    assert_eq!(hub.to_string(), said);
    assert_eq!(DownloadError::from(hub).to_string(), said);
}
