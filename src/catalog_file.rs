//! Shared file loading and TOML decoding for game catalogs.

use std::{fs, path::Path};

use serde::de::DeserializeOwned;

pub(crate) fn load<T>(
    path: &Path,
    parse: impl FnOnce(&str) -> Result<T, String>,
) -> Result<T, String> {
    let contents = fs::read_to_string(path)
        .map_err(|error| format!("{}: could not read file: {error}", path.display()))?;
    parse(&contents).map_err(|error| format!("{}: {error}", path.display()))
}

pub(crate) fn parse<T: DeserializeOwned>(contents: &str) -> Result<T, String> {
    toml::from_str(contents).map_err(|error| format!("invalid TOML: {error}"))
}
