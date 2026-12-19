//! What the build does with a library an older gglib made, as its config
//! asks: the desktop's refuses it, the phone's sets it aside.

use gglib_core::ports::NoopEmitter;
use gglib_core::ports::huggingface::fake_hub::FakeHub;

use super::*;
use crate::config::OnOlderLibrary;

/// An older library at `dir/gglib.db`, and a model file in `dir/models`.
async fn older_library_beside_a_model(dir: &std::path::Path) -> std::path::PathBuf {
    let models = dir.join("models");
    std::fs::create_dir(&models).unwrap();
    std::fs::write(models.join("model.gguf"), b"weights").unwrap();
    let db = dir.join("gglib.db");
    gglib_db::write_older_database(&db).await.unwrap();
    db
}

async fn build(config: BootstrapConfig) -> Result<BuiltCore> {
    CoreBootstrap::build_with_hub(config, Arc::new(NoopEmitter), Arc::new(FakeHub::default())).await
}

#[tokio::test]
async fn a_config_for_a_database_refuses_an_older_library() {
    let dir = tempfile::tempdir().unwrap();
    let db = older_library_beside_a_model(dir.path()).await;
    let written = std::fs::read(&db).unwrap();

    let Err(error) = build(BootstrapConfig::for_db(db.clone())).await else {
        panic!("an older library is refused");
    };

    assert!(error.is::<gglib_db::OlderLibrary>(), "{error}");
    assert_eq!(std::fs::read(&db).unwrap(), written);
    assert!(!dir.path().join("gglib.db.old").exists());
}

#[tokio::test]
async fn a_config_that_sets_an_older_library_aside_opens_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let db = older_library_beside_a_model(dir.path()).await;
    let written = std::fs::read(&db).unwrap();

    let built = build(BootstrapConfig {
        models_dir: Some(dir.path().join("models")),
        on_older_library: OnOlderLibrary::SetAside,
        ..BootstrapConfig::for_db(db.clone())
    })
    .await
    .expect("a new library opens");

    let generation: i64 = sqlx::query_scalar("SELECT generation FROM schema_generation")
        .fetch_one(&built.pool)
        .await
        .unwrap();
    assert_eq!(generation, gglib_db::SCHEMA_GENERATION);
    assert_eq!(
        std::fs::read(dir.path().join("gglib.db.old")).unwrap(),
        written
    );
    assert_eq!(
        std::fs::read(dir.path().join("models").join("model.gguf")).unwrap(),
        b"weights"
    );
}
