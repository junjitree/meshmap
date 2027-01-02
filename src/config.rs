//! Settings, from one TOML file. See `meshmap.example.toml`.

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Address to serve the page on, e.g. `127.0.0.1:3000`.
    pub listen: String,
    pub database: PathBuf,
    /// How long packets, and nodes nobody has heard since, are kept.
    #[serde(default = "default_keep_days")]
    pub keep_days: u32,
    /// Whose names to read from messages on the Public channel, so that they can
    /// find their own. `"*"` means everyone's. Nobody's unless listed.
    #[serde(default)]
    pub read_senders: Vec<String>,
    pub broker: Broker,
    pub map: Map,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Broker {
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    /// Both or neither. The password stays in its own file, so that this one
    /// can be shared.
    pub login: Option<Login>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Login {
    pub username: String,
    pub password_file: PathBuf,
}

/// What the page shows before anyone moves the map. Sent to the browser.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Map {
    pub title: String,
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
}

fn default_keep_days() -> u32 {
    7
}

fn default_port() -> u16 {
    1883
}

impl Config {
    pub fn load(path: &Path) -> io::Result<Self> {
        toml::from_str(&fs::read_to_string(path)?).map_err(io::Error::other)
    }
}

impl Login {
    pub fn password(&self) -> io::Result<String> {
        Ok(fs::read_to_string(&self.password_file)?
            .trim_end_matches(['\r', '\n'])
            .to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_is_valid() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("meshmap.example.toml");
        let config = Config::load(&path).unwrap();
        assert!(config.broker.login.is_some());
    }
}
