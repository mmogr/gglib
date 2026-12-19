//! Whether a model being served uses a file on disk.
//!
//! A download that would replace a file asks first: a server reading a
//! model's file must not have it renamed over while it runs.

use std::path::Path;

use async_trait::async_trait;

/// A model being served, as a refusal names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServedModel {
    /// The model's name.
    pub name: String,
    /// The port its server listens on.
    pub port: u16,
}

/// What is being served, as a download asks it.
#[async_trait]
pub trait ServedFilesPort: Send + Sync {
    /// The model being served that uses the file at `path`, when one does.
    async fn served_model_using(&self, path: &Path) -> Option<ServedModel>;
}

/// The sentence a replacement of `file` is refused with while `model`, which
/// uses it, is being served.
#[must_use]
pub fn served_refusal(file: &str, model: &ServedModel) -> String {
    format!(
        "{file} is used by model '{}', which is being served on port {}. Stop its server first.",
        model.name, model.port
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_the_file_the_model_and_its_port() {
        let model = ServedModel {
            name: "Zeta".to_owned(),
            port: 9000,
        };

        assert_eq!(
            served_refusal("ae.safetensors", &model),
            "ae.safetensors is used by model 'Zeta', which is being served on port 9000. Stop \
             its server first."
        );
    }
}
