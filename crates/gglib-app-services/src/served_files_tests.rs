//! Tests for [`ServedFiles`].

use gglib_core::domain::NewModel;
use gglib_db::CoreFactory;
use gglib_db::setup::setup_test_database;

use super::*;
use crate::test_support::RunningRuntime;

/// A file the served model's row names, a later shard of it among them, is
/// in use, by the model's name and port; a file no served model uses is
/// not.
#[tokio::test]
async fn a_file_the_served_model_uses_is_in_use_and_another_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("m-00001-of-00002.gguf");
    let second = dir.path().join("m-00002-of-00002.gguf");
    let other = dir.path().join("other.gguf");
    for file in [&first, &second, &other] {
        std::fs::write(file, b"x").unwrap();
    }
    let repos = CoreFactory::build_repos(setup_test_database().await.unwrap());
    let served = repos
        .models
        .insert(&NewModel::new(
            "m".to_owned(),
            first,
            None,
            chrono::Utc::now(),
        ))
        .await
        .unwrap();
    let files = ServedFiles {
        runtime: Arc::new(RunningRuntime::new(served.id, 5500)),
        models: repos.models.clone(),
        model_files: repos.model_files.clone(),
    };

    assert_eq!(
        files.served_model_using(&second).await,
        Some(ServedModel {
            name: "running-model".to_owned(),
            port: 5500,
        })
    );
    assert_eq!(files.served_model_using(&other).await, None);
}
