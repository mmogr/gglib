//! A file check's verdict and the words it is read in.
//!
//! [`OverallHealth::of`] is the one rule turning each file's health into the
//! model's, [`ShardHealth::is_damaged`] the one rule for which files a
//! repair fetches again, and [`OverallHealth::word`], [`ShardHealth::word`]
//! and [`damaged_line`] the one place their words are written: `gglib model
//! verify` prints them, the state-words test records them in
//! `contracts/vocabulary/words.json`, and the GUI's word tables are held to
//! that file. The damaged line is served on the report, in [`Damage`].

use super::model_verification::{Damage, OverallHealth, ShardHealth, ShardHealthReport};

impl OverallHealth {
    /// Every verdict, in display order.
    pub const ALL: [Self; 2] = [Self::Healthy, Self::Unhealthy];

    /// The verdict on a model whose files are `files`: unhealthy when any
    /// is corrupt or missing, else healthy. Every file has a record with a
    /// SHA-256, and a check of a model with no records is refused before it
    /// starts, so each file read was compared.
    #[must_use]
    pub fn of<'a>(files: impl IntoIterator<Item = &'a ShardHealth>) -> Self {
        if files.into_iter().any(ShardHealth::is_damaged) {
            Self::Unhealthy
        } else {
            Self::Healthy
        }
    }

    /// The word a person reads.
    #[must_use]
    pub const fn word(&self) -> &'static str {
        match self {
            Self::Healthy => "Healthy",
            Self::Unhealthy => "Unhealthy",
        }
    }
}

impl ShardHealth {
    /// Whether the file is corrupt or missing: one a repair fetches again.
    #[must_use]
    pub const fn is_damaged(&self) -> bool {
        matches!(self, Self::Corrupt { .. } | Self::Missing)
    }

    /// One of each health, in display order; the corrupt one's hashes are
    /// empty.
    #[must_use]
    pub const fn all() -> [Self; 3] {
        [
            Self::Healthy,
            Self::Corrupt {
                expected: String::new(),
                actual: String::new(),
            },
            Self::Missing,
        ]
    }

    /// The word a person reads.
    #[must_use]
    pub const fn word(&self) -> &'static str {
        match self {
            Self::Healthy => "Healthy",
            Self::Corrupt { .. } => "Corrupt",
            Self::Missing => "Missing",
        }
    }
}

impl Damage {
    /// The damaged files among `shards`, or `None` when none is.
    #[must_use]
    pub fn of(shards: &[ShardHealthReport]) -> Option<Self> {
        let files: Vec<usize> = shards
            .iter()
            .filter(|s| s.health.is_damaged())
            .map(|s| s.index)
            .collect();
        let line = damaged_line(files.len())?;
        Some(Self { files, line })
    }
}

/// How many files a check found damaged, as a person reads it: `1 file
/// damaged`, `2 files damaged`; `None` for none.
#[must_use]
pub fn damaged_line(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 file damaged".to_owned()),
        n => Some(format!("{n} files damaged")),
    }
}
