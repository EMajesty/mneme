#![allow(dead_code)]
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub library: LibraryConfig,
    pub interface: InterfaceConfig,
    #[serde(default)]
    pub open: std::collections::BTreeMap<String, String>,
    #[serde(skip)]
    pub path: Option<PathBuf>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryConfig {
    pub roots: Vec<String>,
    #[serde(default = "yes")]
    pub sync_on_startup: bool,
    #[serde(default = "formats")]
    pub formats: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterfaceConfig {
    #[serde(default = "auto")]
    pub covers: String,
    #[serde(default = "yes")]
    pub details: bool,
    #[serde(default = "title")]
    pub sort: String,
}
fn yes() -> bool {
    true
}
fn auto() -> String {
    "auto".into()
}
fn title() -> String {
    "title".into()
}
fn formats() -> Vec<String> {
    ["epub", "pdf", "mobi", "azw3"]
        .into_iter()
        .map(str::to_string)
        .collect()
}
impl Default for Config {
    fn default() -> Self {
        Self {
            library: LibraryConfig {
                roots: vec![],
                sync_on_startup: true,
                formats: formats(),
            },
            interface: InterfaceConfig {
                covers: auto(),
                details: true,
                sort: title(),
            },
            open: Default::default(),
            path: None,
        }
    }
}
impl Config {
    pub fn load(override_path: Option<&Path>) -> Result<Self> {
        let p = override_path.map(PathBuf::from).unwrap_or_else(config_path);
        if !p.exists() {
            let mut c = Self::default();
            c.path = Some(p);
            return Ok(c);
        }
        let text = fs::read_to_string(&p).context("read config")?;
        let mut c: Self = toml::from_str(&text).context("parse config")?;
        c.path = Some(p);
        Ok(c)
    }
    pub fn save(&self) -> Result<()> {
        let p = self.path.clone().unwrap_or_else(config_path);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(p, toml::to_string_pretty(self)?)?;
        Ok(())
    }
    pub fn data_dir(&self) -> Result<PathBuf> {
        Ok(xdg("XDG_DATA_HOME", ".local/share")?.join("mneme"))
    }
    pub fn cache_dir(&self) -> Result<PathBuf> {
        Ok(xdg("XDG_CACHE_HOME", ".cache")?.join("mneme/covers"))
    }
    pub fn roots(&self) -> Vec<PathBuf> {
        self.library.roots.iter().map(|r| expand(r)).collect()
    }
}
fn xdg(var: &str, fallback: &str) -> Result<PathBuf> {
    Ok(std::env::var_os(var)
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(fallback)))
        .context("home directory unavailable")?)
}
fn config_path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".config")))
        .unwrap()
        .join("mneme/config.toml")
}
pub fn expand(s: &str) -> PathBuf {
    if s == "~" {
        dirs::home_dir().unwrap_or_default()
    } else if let Some(x) = s.strip_prefix("~/") {
        dirs::home_dir().unwrap_or_default().join(x)
    } else {
        PathBuf::from(s)
    }
}
