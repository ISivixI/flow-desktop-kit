//! What you picked, kept in ~/.config/flow-rgb/settings.json, so it can be put back at sign-in.

use crate::device::ZoneState;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy)]
pub struct Saved {
    pub mode: u8,
    pub rgb: [u8; 3],
    pub speed: u8,
}

impl From<ZoneState> for Saved {
    fn from(s: ZoneState) -> Self {
        Saved { mode: s.mode, rgb: s.rgb, speed: s.speed }
    }
}

impl From<Saved> for ZoneState {
    fn from(s: Saved) -> Self {
        ZoneState { mode: s.mode, rgb: s.rgb, speed: s.speed }
    }
}

#[derive(Serialize, Deserialize, Default)]
pub struct Settings {
    /// One effect for every zone.
    #[serde(default = "yes")]
    pub sync: bool,
    /// By zone number.
    #[serde(default)]
    pub zones: BTreeMap<u8, Saved>,
}

fn yes() -> bool {
    true
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into()))
}

fn config_dir() -> PathBuf {
    std::env::var("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".config"))
}

pub fn path() -> PathBuf {
    config_dir().join("flow-rgb/settings.json")
}

pub fn autostart_path() -> PathBuf {
    config_dir().join("autostart/flow-rgb-restore.desktop")
}

impl Settings {
    pub fn load() -> Option<Settings> {
        serde_json::from_str(&std::fs::read_to_string(path()).ok()?).ok()
    }

    /// Save, and make sure your lighting is put back at each sign-in.
    pub fn save(&self) -> std::io::Result<()> {
        let p = path();
        std::fs::create_dir_all(p.parent().unwrap())?;
        let tmp = p.with_extension("json.new");
        std::fs::write(&tmp, serde_json::to_string_pretty(self).unwrap())?;
        std::fs::rename(&tmp, &p)?;
        let a = autostart_path();
        if !a.exists() {
            let exe = std::env::current_exe().map(|e| e.display().to_string())
                .unwrap_or_else(|_| "flow-rgb".into());
            std::fs::create_dir_all(a.parent().unwrap())?;
            std::fs::write(&a, format!(
                "[Desktop Entry]\nType=Application\nName=RGB Lighting (sign-in)\n\
                 Exec={} --restore\nNoDisplay=true\n", exe))?;
        }
        Ok(())
    }
}
