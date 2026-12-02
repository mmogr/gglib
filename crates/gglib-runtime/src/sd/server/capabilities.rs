//! Whether a ready `sd-server` can draw with the model it was given: `GET
//! /sdcpp/v1/capabilities`, asked once by a launch.
//!
//! sd-server master-1141 lists `sd-cpp-local` at `/v1/models` as soon as it
//! has a model's path, before it has read the main file, so a file cut
//! short or of a family it does not draw is ready by that answer. Its
//! capabilities answer runs the check a draw runs first and lists what it
//! can draw as `supported_modes`: `["img_gen"]` for a model it can draw
//! with, `[]` for one it cannot. It never says why (`runtime.error` is null
//! either way).

use serde::Deserialize;

/// What the capabilities answer says about drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CanDraw {
    /// `supported_modes` holds `img_gen`.
    Yes,
    /// A 200 whose `supported_modes` has no `img_gen`.
    No,
    /// The answer could not be read as either, for this reason.
    Unknown(String),
}

#[derive(Deserialize)]
struct Capabilities {
    supported_modes: Vec<String>,
}

/// What an answer of `status` with `body` says.
pub(crate) fn can_draw(status: u16, body: &str) -> CanDraw {
    if status != 200 {
        return CanDraw::Unknown(format!("sd-server answered {status}"));
    }
    match serde_json::from_str::<Capabilities>(body) {
        Ok(read) if read.supported_modes.iter().any(|mode| mode == "img_gen") => CanDraw::Yes,
        Ok(_) => CanDraw::No,
        Err(e) => CanDraw::Unknown(format!("an unreadable answer: {e}")),
    }
}

/// Ask the `sd-server` on `port`, on the loopback, once.
pub(crate) async fn ask_can_draw(port: u16) -> CanDraw {
    let url = format!("http://127.0.0.1:{port}/sdcpp/v1/capabilities");
    let answer = async {
        let response = crate::health::loopback_client()?.get(url).send().await?;
        let status = response.status().as_u16();
        Ok::<_, reqwest::Error>((status, response.text().await?))
    };
    match answer.await {
        Ok((status, body)) => can_draw(status, &body),
        Err(e) => CanDraw::Unknown(format!("could not ask sd-server: {e}")),
    }
}

#[cfg(test)]
#[path = "capabilities_tests.rs"]
mod tests;
