//! Portable / `%APPDATA%` atomic storage for `config.json`, `profiles/`, and `recordings/`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;

use super::{infer_transmission_style, AppConfig, CarProfile, TransmissionStyle};

/// Resolve a writable base directory (next to the exe if portable & writable, else `%APPDATA%\EvoShiftTCU`).
pub fn resolve_base_dir() -> PathBuf {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(dir) = exe_path.parent() {
            if is_dir_writable(dir) {
                return dir.to_path_buf();
            }
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let dir = PathBuf::from(appdata).join("EvoShiftTCU");
        let _ = fs::create_dir_all(&dir);
        return dir;
    }
    PathBuf::from(".")
}

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(".evoshift_write_probe");
    if fs::write(&probe, b"ok").is_ok() {
        let _ = fs::remove_file(&probe);
        true
    } else {
        false
    }
}

/// Sanitize a car model string into a safe Windows filename stem.
pub fn sanitize_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c.to_ascii_lowercase());
        } else if (c.is_whitespace() || c == '.' || c == '/' || c == '\\')
            && !out.ends_with('_')
        {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "unknown_car".to_string()
    } else {
        trimmed.to_string()
    }
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(value)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(&tmp, data)?;
    // On Windows fs::rename fails if target exists in some cases; remove gracefully if needed.
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path)?;
    }
    Ok(())
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let content = fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

pub struct Storage {
    base_dir: PathBuf,
}

impl Storage {
    pub fn new(base_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(base_dir.join("profiles"));
        let _ = fs::create_dir_all(base_dir.join("recordings"));
        Self { base_dir }
    }

    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    pub fn config_path(&self) -> PathBuf {
        self.base_dir.join("config.json")
    }

    pub fn profile_path(&self, car_model: &str) -> PathBuf {
        let stem = sanitize_filename(car_model);
        self.base_dir.join("profiles").join(format!("{stem}.json"))
    }

    pub fn recordings_dir(&self) -> PathBuf {
        self.base_dir.join("recordings")
    }

    pub fn load_config(&self) -> AppConfig {
        read_json(&self.config_path()).unwrap_or_default()
    }

    pub fn save_config(&self, config: &AppConfig) -> io::Result<()> {
        write_json_atomic(&self.config_path(), config)
    }

    pub fn load_car_profile(&self, car_model: &str, default_style: TransmissionStyle) -> CarProfile {
        let key = if car_model.trim().is_empty() {
            "unknown_car"
        } else {
            car_model.trim()
        };
        if let Some(mut profile) = read_json::<CarProfile>(&self.profile_path(key)) {
            if profile.car_model.is_empty() {
                profile.car_model = key.to_string();
            }
            crate::tcu::gear_learner::GearRatioLearner::sanitize_profile_ratios(&mut profile);
            crate::tcu::car_learner::CarLearner::sanitize_profile_curves(&mut profile);
            return profile;
        }
        CarProfile::new(key, default_style)
    }

    /// Load an existing car profile untouched, or infer a fitting `TransmissionStyle` for a brand-new car.
    pub fn load_car_profile_for_frame(
        &self,
        car_model: &str,
        max_gears: u8,
        redline_rpm: u32,
        fallback: TransmissionStyle,
    ) -> CarProfile {
        let key = if car_model.trim().is_empty() {
            "unknown_car"
        } else {
            car_model.trim()
        };
        if let Some(mut profile) = read_json::<CarProfile>(&self.profile_path(key)) {
            if profile.car_model.is_empty() {
                profile.car_model = key.to_string();
            }
            crate::tcu::gear_learner::GearRatioLearner::sanitize_profile_ratios(&mut profile);
            crate::tcu::car_learner::CarLearner::sanitize_profile_curves(&mut profile);
            return profile;
        }
        let inferred = infer_transmission_style(key, max_gears, redline_rpm, fallback);
        CarProfile::new(key, inferred)
    }

    pub fn save_car_profile(&self, profile: &CarProfile) -> io::Result<()> {
        if profile.car_model.trim().is_empty() {
            return Ok(());
        }
        write_json_atomic(&self.profile_path(&profile.car_model), profile)
    }
}
