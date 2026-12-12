//! Shared file loading, TOML decoding, and validation reporting for game catalogs.

use std::{fs, path::Path};

use serde::de::DeserializeOwned;

/// Loads and validates a catalog backed by one TOML file.
pub(crate) trait Catalog: Sized {
    type File: DeserializeOwned;
    type Context<'a>;

    fn load(path: &Path, context: Self::Context<'_>) -> Result<Self, String> {
        let contents = fs::read_to_string(path)
            .map_err(|error| format!("{}: could not read file: {error}", path.display()))?;
        Self::parse(&contents, context).map_err(|error| format!("{}: {error}", path.display()))
    }

    fn parse(contents: &str, context: Self::Context<'_>) -> Result<Self, String> {
        let file = toml::from_str(contents).map_err(|error| format!("invalid TOML: {error}"))?;
        Self::from_file(file, context)
    }

    fn from_file(file: Self::File, context: Self::Context<'_>) -> Result<Self, String>;
}

/// Collects definition errors so a catalog can report them together.
#[derive(Default)]
pub(crate) struct Validation {
    problems: Vec<String>,
}

impl Validation {
    pub(crate) fn push(&mut self, problem: String) {
        self.problems.push(problem);
    }

    pub(crate) fn finish<T>(self, kind: &str, value: T) -> Result<T, String> {
        if self.problems.is_empty() {
            Ok(value)
        } else {
            Err(format!(
                "{kind} validation failed:\n- {}",
                self.problems.join("\n- ")
            ))
        }
    }
}
