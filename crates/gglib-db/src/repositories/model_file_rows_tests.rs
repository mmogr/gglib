//! A model's records are written with its row and its links, in one
//! transaction, and read back by the files repository.

use std::path::PathBuf;

use chrono::Utc;
use gglib_core::domain::{
    ComponentRole, ImageFamily, ModelComponent, ModelFile, ModelFileRole, ModelRecords, NewModel,
    NewModelFile, SameFile,
};
use gglib_core::ports::ModelFilesRepositoryPort;
use gglib_core::{ModelRepository, RepositoryError};

use crate::repositories::{ModelFilesRepository, SqliteModelRepository};
use crate::setup::setup_test_database;

const REPO: &str = "owner/zeta-GGUF";
const VAE: &str = "/models/o_vae/ae.safetensors";

async fn library() -> (SqliteModelRepository, ModelFilesRepository) {
    let pool = setup_test_database().await.unwrap();
    (
        SqliteModelRepository::new(pool.clone()),
        ModelFilesRepository::new(pool),
    )
}

/// A model downloaded from [`REPO`], its first file at `path` there.
fn downloaded(name: &str, path: &str) -> NewModel {
    let file = PathBuf::from("/models/owner_zeta-GGUF").join(path);
    let mut model = NewModel::new(name.to_owned(), file, Some(7.0), Utc::now());
    model.hf_repo_id = Some(REPO.to_owned());
    model.variant_label = Some("Q8_0".to_owned());
    model
}

fn file(index: i32, path: &str, role: ModelFileRole, digit: char) -> NewModelFile {
    NewModelFile {
        file_index: index,
        file_path: path.to_owned(),
        role,
        size: 1024 * u64::try_from(index + 1).unwrap(),
        sha256: digit.to_string().repeat(64),
    }
}

fn records(files: &[NewModelFile]) -> ModelRecords {
    ModelRecords {
        files: files.to_vec(),
        same_file_elsewhere: Vec::new(),
    }
}

fn as_read(files: &[NewModelFile], model_id: i64) -> Vec<ModelFile> {
    files
        .iter()
        .map(|file| file.clone().of_model(model_id))
        .collect()
}

/// A model's files are recorded with their roles, sizes and SHA-256s and
/// read back in file order; storing the model again replaces them.
#[tokio::test]
async fn a_models_records_are_written_with_it_and_replaced_with_it() {
    let (models, files) = library().await;
    let mut new = downloaded("zeta", "z.gguf");
    new.image_family = Some(ImageFamily::Flux1);
    new.components = vec![ModelComponent {
        role: ComponentRole::Vae,
        path: PathBuf::from(VAE),
    }];
    let old = [
        file(0, "z.gguf", ModelFileRole::Weights, 'a'),
        file(1, "mmproj.gguf", ModelFileRole::Projector, 'b'),
        file(2, VAE, ModelFileRole::Component(ComponentRole::Vae), 'c'),
    ];

    let id = models
        .store(&new, None, Some(&records(&old)))
        .await
        .unwrap()
        .id;
    assert_eq!(files.get_by_model_id(id).await.unwrap(), as_read(&old, id));

    let next = [file(0, "z.gguf", ModelFileRole::Weights, 'd')];
    models
        .store(&new, Some(id), Some(&records(&next)))
        .await
        .unwrap();
    assert_eq!(files.get_by_model_id(id).await.unwrap(), as_read(&next, id));
}

/// A component's record is written only for the file the model links once its
/// links are written: a role it links another file in gets none.
#[tokio::test]
async fn a_component_the_model_does_not_link_gets_no_record() {
    let (models, files) = library().await;
    let link = |path: &str| {
        vec![ModelComponent {
            role: ComponentRole::Vae,
            path: PathBuf::from(path),
        }]
    };
    let mut new = downloaded("zeta", "z.gguf");
    new.components = link("/models/mine.safetensors");
    let id = models.insert(&new).await.unwrap().id;

    // The link held is kept, so the one offered is not the model's.
    new.components = link(VAE);
    let weights = file(0, "z.gguf", ModelFileRole::Weights, 'a');
    let vae = file(1, VAE, ModelFileRole::Component(ComponentRole::Vae), 'c');
    models
        .store(&new, Some(id), Some(&records(&[weights.clone(), vae])))
        .await
        .unwrap();

    assert_eq!(
        files.get_by_model_id(id).await.unwrap(),
        as_read(&[weights], id)
    );
}

/// Another model's record of the same file takes the size and SHA-256 just
/// verified, and nothing else of it changes.
#[tokio::test]
async fn another_models_record_of_the_same_file_takes_its_size_and_sha256() {
    let (models, files) = library().await;
    let shared = [
        file(0, "a.gguf", ModelFileRole::Weights, 'a'),
        file(1, "mmproj.gguf", ModelFileRole::Projector, 'b'),
    ];
    let other = models
        .store(&downloaded("a", "a.gguf"), None, Some(&records(&shared)))
        .await
        .unwrap()
        .id;

    let with_same = ModelRecords {
        files: vec![file(0, "b.gguf", ModelFileRole::Weights, 'c')],
        same_file_elsewhere: vec![SameFile {
            model_id: other,
            file_path: "mmproj.gguf".to_owned(),
            size: 4096,
            sha256: "e".repeat(64),
        }],
    };
    models
        .store(&downloaded("b", "b.gguf"), None, Some(&with_same))
        .await
        .unwrap();

    let theirs = files.get_by_model_id(other).await.unwrap();
    assert_eq!(theirs[0], shared[0].clone().of_model(other));
    assert_eq!(
        (theirs[1].size, theirs[1].sha256.as_str()),
        (4096, "e".repeat(64).as_str())
    );
    assert_eq!(theirs[1].role, ModelFileRole::Projector);
}

/// A record the schema refuses, its SHA-256 not 64 characters, takes the
/// whole write with it: the row, its links and its records stay as they
/// were.
#[tokio::test]
async fn a_record_that_fails_writes_nothing_at_all() {
    let (models, files) = library().await;
    let kept = [file(0, "z.gguf", ModelFileRole::Weights, 'a')];
    let id = models
        .store(&downloaded("zeta", "z.gguf"), None, Some(&records(&kept)))
        .await
        .unwrap()
        .id;

    let mut changed = downloaded("zeta", "sub/z.gguf");
    changed.projector_path = Some(PathBuf::from("/models/new-mmproj.gguf"));
    changed.components = vec![ModelComponent {
        role: ComponentRole::Vae,
        path: PathBuf::from(VAE),
    }];
    let mut short = file(0, "sub/z.gguf", ModelFileRole::Weights, 'b');
    short.sha256 = "b".repeat(40);
    let refused = models
        .store(&changed, Some(id), Some(&records(&[short])))
        .await;

    assert!(
        matches!(refused, Err(RepositoryError::Storage(_))),
        "{refused:?}"
    );
    let stored = models.get_by_id(id).await.unwrap();
    assert_eq!(
        stored.file_path,
        PathBuf::from("/models/owner_zeta-GGUF/z.gguf")
    );
    assert_eq!(stored.projector_path, None);
    assert!(stored.components.is_empty());
    assert_eq!(files.get_by_model_id(id).await.unwrap(), as_read(&kept, id));
}

/// What the answer needs is read before anything is committed: one of the
/// model's links cannot be read, and the registration fails with nothing
/// written, so its caller may put the old files back.
#[tokio::test]
async fn a_registration_that_cannot_be_read_back_writes_nothing() {
    let (models, files) = library().await;
    let kept = [file(0, "z.gguf", ModelFileRole::Weights, 'a')];
    let id = models
        .store(&downloaded("zeta", "z.gguf"), None, Some(&records(&kept)))
        .await
        .unwrap()
        .id;
    sqlx::query("INSERT INTO model_components (model_id, role, path) VALUES (?, 'vae', x'ff')")
        .bind(id)
        .execute(models.pool())
        .await
        .unwrap();

    let new = [file(0, "sub/z.gguf", ModelFileRole::Weights, 'b')];
    let refused = models
        .store(
            &downloaded("zeta", "sub/z.gguf"),
            Some(id),
            Some(&records(&new)),
        )
        .await;

    assert!(
        matches!(refused, Err(RepositoryError::Storage(_))),
        "{refused:?}"
    );
    assert_eq!(files.get_by_model_id(id).await.unwrap(), as_read(&kept, id));
}
