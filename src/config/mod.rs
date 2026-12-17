pub mod auth;

use crate::error::CliError;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Deserialize, Serialize, Default, Debug)]
pub struct Config {
    pub auth: Option<AuthConfig>,
    pub defaults: Option<DefaultsConfig>,
}

#[derive(Deserialize, Serialize)]
pub struct AuthConfig {
    pub api_key: Option<String>,
}

impl fmt::Debug for AuthConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthConfig")
            .field("api_key", &self.api_key.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

#[derive(Deserialize, Serialize, Debug)]
pub struct DefaultsConfig {
    pub team: Option<String>,
    pub format: Option<String>,
}

impl Config {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("linear-mg")
            .join("config.toml")
    }

    pub fn load() -> Result<Self, CliError> {
        let path = Self::path();
        if path.exists() {
            let content = std::fs::read_to_string(&path)?;
            toml::from_str(&content)
                .map_err(|e| CliError::TomlParse(parse_error_location(&path, &content, &e)))
        } else {
            Ok(Config::default())
        }
    }

    pub fn save(&self) -> Result<(), CliError> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = toml::to_string_pretty(self)?;
        std::fs::write(&path, content)?;
        Ok(())
    }

    pub fn api_key(&self) -> Option<&str> {
        self.auth.as_ref()?.api_key.as_deref()
    }
}

/// toml's own error text quotes the offending line or value, which may be the API key.
fn parse_error_location(path: &Path, contents: &str, err: &toml::de::Error) -> String {
    match err.span().and_then(|span| contents.get(..span.start)) {
        Some(before) => format!(
            "invalid config at {} line {}",
            path.display(),
            before.matches('\n').count() + 1
        ),
        None => format!("invalid config at {}", path.display()),
    }
}
