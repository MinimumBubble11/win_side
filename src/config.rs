use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockEdge {
    Left,
    #[default]
    Right,
}

impl DockEdge {
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "左侧",
            Self::Right => "右侧",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockMode {
    #[default]
    Appbar,
    Overlay,
}

impl DockMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Appbar => "占用工作区",
            Self::Overlay => "悬浮覆盖",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Preferred / last expanded side. Handle strips exist on both sides.
    pub edge: DockEdge,
    pub dock_mode: DockMode,
    pub expanded_width_dp: f32,
    /// Physical size (in dp) of each floating edge ear while collapsed.
    pub handle_width_dp: f32,
    pub handle_height_dp: f32,
    /// Normalized vertical position (0..1) of the left/right handle triangles.
    pub left_handle_y: f32,
    pub right_handle_y: f32,
    /// Last collapsed state; also used as the initial state on the next launch.
    pub start_collapsed: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            edge: DockEdge::Right,
            dock_mode: DockMode::Appbar,
            expanded_width_dp: 360.0,
            handle_width_dp: 28.0,
            handle_height_dp: 56.0,
            left_handle_y: 0.5,
            right_handle_y: 0.5,
            start_collapsed: true,
        }
    }
}

impl Config {
    pub fn sanitize(&mut self) {
        const MIN_EXPANDED: f32 = 288.0;
        const MAX_EXPANDED: f32 = 640.0;
        const MIN_EAR_WIDTH: f32 = 20.0;
        const MAX_EAR_WIDTH: f32 = 48.0;
        const MIN_EAR_HEIGHT: f32 = 40.0;
        const MAX_EAR_HEIGHT: f32 = 96.0;
        const MIN_Y: f32 = 0.05;
        const MAX_Y: f32 = 0.95;

        let defaults = Config::default();
        if !self.expanded_width_dp.is_finite() {
            self.expanded_width_dp = defaults.expanded_width_dp;
        }
        if !self.handle_width_dp.is_finite() {
            self.handle_width_dp = defaults.handle_width_dp;
        }
        if !self.handle_height_dp.is_finite() {
            self.handle_height_dp = defaults.handle_height_dp;
        }
        if !self.left_handle_y.is_finite() {
            self.left_handle_y = 0.5;
        }
        if !self.right_handle_y.is_finite() {
            self.right_handle_y = 0.5;
        }

        self.expanded_width_dp = self
            .expanded_width_dp
            .clamp(MIN_EXPANDED, MAX_EXPANDED)
            .round();
        self.handle_width_dp = self
            .handle_width_dp
            .clamp(MIN_EAR_WIDTH, MAX_EAR_WIDTH)
            .round();
        self.handle_height_dp = self
            .handle_height_dp
            .clamp(MIN_EAR_HEIGHT, MAX_EAR_HEIGHT)
            .round();
        self.left_handle_y = self.left_handle_y.clamp(MIN_Y, MAX_Y);
        self.right_handle_y = self.right_handle_y.clamp(MIN_Y, MAX_Y);
    }

    pub fn set_handle_y(&mut self, edge: DockEdge, y: f32) {
        if !y.is_finite() {
            return;
        }
        let y = y.clamp(0.05, 0.95);
        match edge {
            DockEdge::Left => self.left_handle_y = y,
            DockEdge::Right => self.right_handle_y = y,
        }
    }
}

pub struct ConfigStore {
    path: PathBuf,
    pub config: Config,
}

impl ConfigStore {
    pub fn load() -> Self {
        let path = default_config_path();
        match Self::load_from(&path) {
            Ok(config) => Self { path, config },
            Err(err) => {
                warn!(error = %err, path = %path.display(), "failed to load config; using defaults");
                let mut store = Self {
                    path,
                    config: Config::default(),
                };
                store.config.sanitize();
                if let Err(save_err) = store.save() {
                    warn!(error = %save_err, "failed to write default config");
                }
                store
            }
        }
    }

    fn load_from(path: &Path) -> Result<Config> {
        if !path.exists() {
            let mut config = Config::default();
            config.sanitize();
            let store = Self {
                path: path.to_path_buf(),
                config,
            };
            store.save().context("writing default config")?;
            info!(path = %path.display(), "created default config");
            return Ok(store.config);
        }

        let text = fs::read_to_string(path)
            .with_context(|| format!("reading config {}", path.display()))?;
        let mut config: Config =
            toml::from_str(&text).with_context(|| format!("parsing config {}", path.display()))?;
        config.sanitize();
        Ok(config)
    }

    pub fn save(&self) -> Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let text = toml::to_string_pretty(&self.config).context("serializing config")?;
        let tmp = self.path.with_extension("toml.tmp");
        fs::write(&tmp, text).with_context(|| format!("writing {}", tmp.display()))?;
        fs::rename(&tmp, &self.path)
            .with_context(|| format!("replacing {}", self.path.display()))?;
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn dir(&self) -> &Path {
        self.path.parent().unwrap_or_else(|| Path::new("."))
    }
}

pub fn default_config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::current_exe()
                .ok()?
                .parent()
                .map(Path::to_path_buf)
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("WinSide").join("config.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_clamps_values() {
        let mut cfg = Config {
            expanded_width_dp: 10.0,
            handle_width_dp: 500.0,
            handle_height_dp: 5.0,
            left_handle_y: -3.0,
            right_handle_y: f32::NAN,
            ..Config::default()
        };
        cfg.sanitize();
        assert_eq!(cfg.expanded_width_dp, 288.0);
        assert_eq!(cfg.handle_width_dp, 48.0);
        assert_eq!(cfg.handle_height_dp, 40.0);
        assert_eq!(cfg.left_handle_y, 0.05);
        assert_eq!(cfg.right_handle_y, 0.5);
    }

    #[test]
    fn handle_y_is_per_side() {
        let mut cfg = Config::default();
        cfg.set_handle_y(DockEdge::Left, 0.2);
        cfg.set_handle_y(DockEdge::Right, 0.8);
        assert_eq!(cfg.left_handle_y, 0.2);
        assert_eq!(cfg.right_handle_y, 0.8);
    }

    #[test]
    fn roundtrip_toml() {
        let cfg = Config {
            edge: DockEdge::Left,
            dock_mode: DockMode::Overlay,
            expanded_width_dp: 400.0,
            handle_width_dp: 36.0,
            handle_height_dp: 72.0,
            left_handle_y: 0.25,
            right_handle_y: 0.75,
            start_collapsed: false,
        };
        let text = toml::to_string_pretty(&cfg).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(cfg, back);
    }
}
