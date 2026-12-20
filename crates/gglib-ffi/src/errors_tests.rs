//! Each error gglib answers maps onto the case an app words.

use std::time::Duration;

use gglib_core::hub_limit::HubBucket;

use super::*;

const REPO: &str = "owner/model-GGUF";

fn network(status: u16) -> DownloadError {
    DownloadError::network_with_status("download failed", status)
}

#[test]
fn the_hubs_refusals_map_case_for_case() {
    let model_id = REPO.to_owned();
    let cases = [
        (
            HfPortError::AuthRequired {
                model_id: model_id.clone(),
            },
            GglibError::AuthRequired,
        ),
        (
            HfPortError::ModelNotFound {
                model_id: model_id.clone(),
            },
            GglibError::NotFound,
        ),
        (
            HfPortError::QuantizationNotFound {
                model_id: model_id.clone(),
                quantization: "Q4_K_M".to_owned(),
            },
            GglibError::NotFound,
        ),
        (
            HfPortError::FileNotFound {
                model_id,
                path: "x.gguf".to_owned(),
            },
            GglibError::NotFound,
        ),
        (
            HfPortError::RateLimited {
                bucket: HubBucket::Api,
                resets_in: Duration::from_secs(10),
            },
            GglibError::RateLimited,
        ),
    ];
    for (hub, expected) in cases {
        assert_eq!(GglibError::from(hub), expected);
    }
}

#[test]
fn a_hub_that_cannot_be_reached_or_read_is_a_network_error_in_its_words() {
    let unreachable = HfPortError::Network {
        message: "dns error".to_owned(),
    };
    let unreadable = HfPortError::InvalidResponse {
        message: "not JSON".to_owned(),
    };

    assert_eq!(
        GglibError::from(unreachable),
        GglibError::Network {
            message: "dns error".to_owned()
        }
    );
    assert_eq!(
        GglibError::from(unreadable),
        GglibError::Network {
            message: "not JSON".to_owned()
        }
    );
}

/// A download's error is the case its class is.
#[test]
fn a_downloads_error_is_the_case_its_class_is() {
    assert_eq!(
        GglibError::from(DownloadError::token_required(REPO)),
        GglibError::AuthRequired
    );
    assert_eq!(
        GglibError::from(DownloadError::no_space(10, 5)),
        GglibError::NoSpace
    );
    assert_eq!(
        GglibError::from(DownloadError::conflict("in use")),
        GglibError::Internal {
            message: "in use".to_owned()
        }
    );
    assert_eq!(GglibError::from(network(429)), GglibError::RateLimited);
    assert_eq!(
        GglibError::from(network(503)),
        GglibError::Network {
            message: "download failed".to_owned()
        }
    );
}

/// What the Hub answers while a download is resolved is the case it is when
/// the Hub is asked directly: one that cannot be reached is the network, a
/// label or a file that is not there is not found.
#[test]
fn a_hub_error_met_while_a_download_is_resolved_keeps_its_case() {
    let down = || HfPortError::Network {
        message: "dns error".to_owned(),
    };
    let no_label = || HfPortError::QuantizationNotFound {
        model_id: REPO.to_owned(),
        quantization: "Q4_K_M".to_owned(),
    };
    let malformed = || HfPortError::InvalidModelId {
        model_id: "foo".to_owned(),
    };
    for (asked, resolved) in [
        (down(), down()),
        (no_label(), no_label()),
        (malformed(), malformed()),
    ] {
        assert_eq!(
            GglibError::from(DownloadError::from(resolved)),
            GglibError::from(asked)
        );
    }
    assert_eq!(
        GglibError::from(malformed()),
        GglibError::Network {
            message: "Invalid model ID format: foo".to_owned()
        }
    );
}

/// A rate limit met while a download was resolved is the app's rate limit.
#[test]
fn a_download_refused_for_the_hubs_rate_limit_is_rate_limited() {
    let limited = DownloadError::from(HfPortError::RateLimited {
        bucket: HubBucket::Api,
        resets_in: Duration::from_secs(10),
    });
    assert_eq!(GglibError::from(limited), GglibError::RateLimited);
}

#[test]
fn a_download_with_nothing_to_fetch_is_not_found() {
    assert_eq!(
        GglibError::from(DownloadError::not_found("x.gguf")),
        GglibError::NotFound
    );
}

/// A full disk reaches the download manager as an I/O error turned into
/// text; the OS's own words for it are what is read.
#[test]
fn a_write_to_a_full_disk_is_no_space() {
    let full = std::io::Error::from_raw_os_error(if cfg!(windows) { 112 } else { 28 });
    let failed_write = DownloadError::io("write", full.to_string());

    assert_eq!(GglibError::from(failed_write), GglibError::NoSpace);
    assert_eq!(GglibError::from_io(&full), GglibError::NoSpace);
}

#[test]
fn any_other_failed_write_is_internal_in_its_words() {
    let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let failed_write = DownloadError::io("write", denied.to_string());

    let mapped = GglibError::from(failed_write);

    assert!(
        matches!(&mapped, GglibError::Internal { message } if message.contains(&denied.to_string())),
        "{mapped:?}"
    );
}

#[test]
fn a_model_the_library_does_not_hold_is_not_found() {
    assert_eq!(
        GglibError::from(RepositoryError::NotFound("model 7".to_owned())),
        GglibError::NotFound
    );
    assert!(matches!(
        GglibError::from(RepositoryError::Storage("locked".to_owned())),
        GglibError::Internal { .. }
    ));
}
