//! Configurações persistentes do SoundDeck Studio.
//!
//! Salva preferências de dispositivos de áudio, mixer, latência, bandeja do sistema
//! e inicialização automática com o Windows.

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("Erro de E/S nas configurações: {0}")]
    Io(#[from] std::io::Error),
    #[error("Erro ao configurar inicialização com Windows: {0}")]
    AutoStart(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub monitor_device: Option<String>,
    pub live_device: Option<String>,
    pub master_volume: f32,
    pub monitor_volume: f32,
    pub live_volume: f32,
    pub live_gain: f32,
    pub balance: f32,
    pub monitor_muted: bool,
    pub live_muted: bool,
    pub latency_frames: u32,
    pub minimize_to_tray: bool,
    pub auto_start_windows: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            monitor_device: None,
            live_device: None,
            master_volume: 1.0,
            monitor_volume: 0.9,
            live_volume: 1.0,
            live_gain: 1.0,
            balance: 0.0,
            monitor_muted: false,
            live_muted: false,
            latency_frames: 512,
            minimize_to_tray: true,
            auto_start_windows: false,
        }
    }
}

pub struct SettingsManager {
    data_dir: PathBuf,
    state: RwLock<AppSettings>,
}

impl SettingsManager {
    pub fn load_or_init(data_dir: PathBuf) -> Result<Self, SettingsError> {
        fs::create_dir_all(&data_dir)?;
        let path = data_dir.join("settings.json");
        let settings = if path.exists() {
            let raw = fs::read_to_string(&path)?;
            serde_json::from_str::<AppSettings>(&raw).unwrap_or_default()
        } else {
            AppSettings::default()
        };

        let mgr = Self {
            data_dir,
            state: RwLock::new(settings),
        };
        mgr.save()?;
        Ok(mgr)
    }

    pub fn get(&self) -> AppSettings {
        self.state.read().clone()
    }

    pub fn update<F>(&self, f: F) -> Result<AppSettings, SettingsError>
    where
        F: FnOnce(&mut AppSettings),
    {
        let updated = {
            let mut guard = self.state.write();
            f(&mut guard);
            guard.clone()
        };
        self.save()?;
        Ok(updated)
    }

    pub fn replace(&self, new_settings: AppSettings) -> Result<AppSettings, SettingsError> {
        {
            let mut guard = self.state.write();
            *guard = new_settings;
        }
        self.save()?;
        Ok(self.get())
    }

    pub fn save(&self) -> Result<(), SettingsError> {
        let path = self.data_dir.join("settings.json");
        let guard = self.state.read();
        let serialized = serde_json::to_string_pretty(&*guard)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(path, serialized)?;
        Ok(())
    }

    /// Ativa ou desativa a inicialização automática com o Windows via Registro do usuário atual.
    #[cfg(target_os = "windows")]
    pub fn apply_windows_autostart(enabled: bool) -> Result<(), SettingsError> {
        use winreg::enums::*;
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
            .map_err(|e| SettingsError::AutoStart(e.to_string()))?;

        const VALUE_NAME: &str = "SoundDeckStudio";
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| SettingsError::AutoStart(e.to_string()))?;
            let cmd = format!("\"{}\"", exe.display());
            key.set_value(VALUE_NAME, &cmd)
                .map_err(|e| SettingsError::AutoStart(e.to_string()))?;
        } else {
            let _ = key.delete_value(VALUE_NAME);
        }
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    pub fn apply_windows_autostart(_enabled: bool) -> Result<(), SettingsError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_persistence() {
        let tmp = std::env::temp_dir().join(format!("sd_set_{}", uuid::Uuid::new_v4()));
        let mgr = SettingsManager::load_or_init(tmp.clone()).unwrap();
        mgr.update(|s| {
            s.latency_frames = 256;
            s.live_gain = 1.25;
        })
        .unwrap();

        let reloaded = SettingsManager::load_or_init(tmp.clone()).unwrap();
        assert_eq!(reloaded.get().latency_frames, 256);
        assert!((reloaded.get().live_gain - 1.25).abs() < 0.001);

        let _ = fs::remove_dir_all(&tmp);
    }
}
