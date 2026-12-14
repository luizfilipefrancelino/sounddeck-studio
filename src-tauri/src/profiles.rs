//! Gerenciamento de perfis e grade de botões do SoundDeck Studio.
//!
//! Suporta múltiplos perfis (TikTok Live, Twitch, YouTube, Memes, Jogos, Personalizado),
//! layouts 4x4, 5x5, 6x6 ou personalizados, reordenação drag-and-drop e backup/restauração.

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProfileError {
    #[error("Perfil não encontrado: {0}")]
    NotFound(String),
    #[error("Não é possível excluir o último perfil restante")]
    CannotDeleteLast,
    #[error("Erro de E/S: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON inválido no backup: {0}")]
    InvalidJson(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum TriggerMode {
    /// Toca uma vez; novo clique reinicia ou sobrepõe conforme `allow_overlap`.
    PlayOnce,
    /// Alterna entre tocar e parar.
    Toggle,
    /// Toca enquanto o botão/atalho estiver pressionado e para ao soltar.
    Hold,
}

impl Default for TriggerMode {
    fn default() -> Self {
        Self::Toggle
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoundButton {
    pub id: String,
    pub slot_index: usize,
    pub sound_id: String,
    pub label: String,
    pub icon: String,
    pub color: String,
    pub image_url: Option<String>,
    pub volume: f32,
    pub looping: bool,
    pub allow_overlap: bool,
    pub trigger_mode: TriggerMode,
    pub hotkey: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeckProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub accent_color: String,
    pub grid_cols: usize,
    pub grid_rows: usize,
    pub buttons: Vec<SoundButton>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfilesDiskData {
    pub active_profile_id: String,
    pub profiles: Vec<DeckProfile>,
}

impl Default for ProfilesDiskData {
    fn default() -> Self {
        let presets = vec![
            ("tiktok", "TikTok Live", "Efeitos rápidos e virais para lives verticais", "🎵", "#00d2ff", 4, 4),
            ("twitch", "Twitch", "Alertas, memes e reações para stream", "🟣", "#a855f7", 5, 4),
            ("youtube", "YouTube", "Vinhetas, transições e efeitos de estúdio", "▶️", "#ef4444", 5, 4),
            ("memes", "Memes", "Acervo rápido de memes clássicos e atuais", "😂", "#f59e0b", 5, 5),
            ("jogos", "Jogos", "Efeitos sonoros para gameplay e squad", "🎮", "#10b981", 4, 4),
            ("custom", "Personalizado", "Seu painel sob medida", "⚡", "#3b82f6", 6, 6),
        ];

        let profiles = presets
            .into_iter()
            .map(|(id, name, desc, icon, color, cols, rows)| DeckProfile {
                id: id.to_string(),
                name: name.to_string(),
                description: desc.to_string(),
                icon: icon.to_string(),
                accent_color: color.to_string(),
                grid_cols: cols,
                grid_rows: rows,
                buttons: Vec::new(),
            })
            .collect();

        Self {
            active_profile_id: "tiktok".to_string(),
            profiles,
        }
    }
}

pub struct ProfileManager {
    data_dir: PathBuf,
    state: RwLock<ProfilesDiskData>,
}

impl ProfileManager {
    pub fn load_or_init(data_dir: PathBuf) -> Result<Self, ProfileError> {
        fs::create_dir_all(&data_dir)?;
        let json_path = data_dir.join("profiles.json");
        let disk_data = if json_path.exists() {
            let raw = fs::read_to_string(&json_path)?;
            serde_json::from_str::<ProfilesDiskData>(&raw).unwrap_or_default()
        } else {
            ProfilesDiskData::default()
        };

        let mgr = Self {
            data_dir,
            state: RwLock::new(disk_data),
        };
        mgr.save()?;
        Ok(mgr)
    }

    pub fn save(&self) -> Result<(), ProfileError> {
        let json_path = self.data_dir.join("profiles.json");
        let guard = self.state.read();
        let serialized = serde_json::to_string_pretty(&*guard)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(json_path, serialized)?;
        Ok(())
    }

    pub fn snapshot(&self) -> ProfilesDiskData {
        self.state.read().clone()
    }

    pub fn get_active_profile(&self) -> DeckProfile {
        let guard = self.state.read();
        guard
            .profiles
            .iter()
            .find(|p| p.id == guard.active_profile_id)
            .cloned()
            .unwrap_or_else(|| guard.profiles[0].clone())
    }

    pub fn set_active_profile(&self, profile_id: &str) -> Result<DeckProfile, ProfileError> {
        {
            let mut guard = self.state.write();
            if !guard.profiles.iter().any(|p| p.id == profile_id) {
                return Err(ProfileError::NotFound(profile_id.to_string()));
            }
            guard.active_profile_id = profile_id.to_string();
        }
        self.save()?;
        Ok(self.get_active_profile())
    }

    pub fn create_profile(
        &self,
        name: String,
        description: String,
        icon: String,
        accent_color: String,
        grid_cols: usize,
        grid_rows: usize,
    ) -> Result<DeckProfile, ProfileError> {
        let profile = DeckProfile {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            description,
            icon,
            accent_color,
            grid_cols: grid_cols.clamp(2, 8),
            grid_rows: grid_rows.clamp(2, 8),
            buttons: Vec::new(),
        };
        {
            let mut guard = self.state.write();
            guard.active_profile_id = profile.id.clone();
            guard.profiles.push(profile.clone());
        }
        self.save()?;
        Ok(profile)
    }

    pub fn update_grid_size(
        &self,
        profile_id: &str,
        grid_cols: usize,
        grid_rows: usize,
    ) -> Result<DeckProfile, ProfileError> {
        let updated = {
            let mut guard = self.state.write();
            let p = guard
                .profiles
                .iter_mut()
                .find(|p| p.id == profile_id)
                .ok_or_else(|| ProfileError::NotFound(profile_id.to_string()))?;
            p.grid_cols = grid_cols.clamp(2, 8);
            p.grid_rows = grid_rows.clamp(2, 8);
            p.clone()
        };
        self.save()?;
        Ok(updated)
    }

    pub fn delete_profile(&self, profile_id: &str) -> Result<ProfilesDiskData, ProfileError> {
        {
            let mut guard = self.state.write();
            if guard.profiles.len() <= 1 {
                return Err(ProfileError::CannotDeleteLast);
            }
            let pos = guard
                .profiles
                .iter()
                .position(|p| p.id == profile_id)
                .ok_or_else(|| ProfileError::NotFound(profile_id.to_string()))?;
            guard.profiles.remove(pos);
            if guard.active_profile_id == profile_id {
                guard.active_profile_id = guard.profiles[0].id.clone();
            }
        }
        self.save()?;
        Ok(self.snapshot())
    }

    /// Adiciona ou atualiza um botão no perfil ativo (ou especificado).
    pub fn upsert_button(
        &self,
        profile_id: &str,
        button: SoundButton,
    ) -> Result<DeckProfile, ProfileError> {
        let updated = {
            let mut guard = self.state.write();
            let p = guard
                .profiles
                .iter_mut()
                .find(|p| p.id == profile_id)
                .ok_or_else(|| ProfileError::NotFound(profile_id.to_string()))?;

            if let Some(existing) = p.buttons.iter_mut().find(|b| b.id == button.id) {
                *existing = button;
            } else {
                // Se o slot já estiver ocupado, substitui ou move para o próximo livre
                p.buttons.retain(|b| b.slot_index != button.slot_index);
                p.buttons.push(button);
            }
            p.buttons.sort_by_key(|b| b.slot_index);
            p.clone()
        };
        self.save()?;
        Ok(updated)
    }

    pub fn next_free_slot(&self, profile_id: &str) -> usize {
        let guard = self.state.read();
        if let Some(p) = guard.profiles.iter().find(|p| p.id == profile_id) {
            let used: std::collections::HashSet<usize> =
                p.buttons.iter().map(|b| b.slot_index).collect();
            let total = p.grid_cols * p.grid_rows;
            for idx in 0..total.max(64) {
                if !used.contains(&idx) {
                    return idx;
                }
            }
            p.buttons.len()
        } else {
            0
        }
    }

    pub fn remove_button(
        &self,
        profile_id: &str,
        button_id: &str,
    ) -> Result<DeckProfile, ProfileError> {
        let updated = {
            let mut guard = self.state.write();
            let p = guard
                .profiles
                .iter_mut()
                .find(|p| p.id == profile_id)
                .ok_or_else(|| ProfileError::NotFound(profile_id.to_string()))?;
            p.buttons.retain(|b| b.id != button_id);
            p.clone()
        };
        self.save()?;
        Ok(updated)
    }

    pub fn remove_buttons_by_sound(&self, sound_id: &str) {
        {
            let mut guard = self.state.write();
            for p in &mut guard.profiles {
                p.buttons.retain(|b| b.sound_id != sound_id);
            }
        }
        let _ = self.save();
    }

    /// Troca ou move um botão de `from_slot` para `to_slot` (drag & drop).
    pub fn move_button_slot(
        &self,
        profile_id: &str,
        from_slot: usize,
        to_slot: usize,
    ) -> Result<DeckProfile, ProfileError> {
        if from_slot == to_slot {
            return Ok(self.get_active_profile());
        }
        let updated = {
            let mut guard = self.state.write();
            let p = guard
                .profiles
                .iter_mut()
                .find(|p| p.id == profile_id)
                .ok_or_else(|| ProfileError::NotFound(profile_id.to_string()))?;

            let idx_from = p.buttons.iter().position(|b| b.slot_index == from_slot);
            let idx_to = p.buttons.iter().position(|b| b.slot_index == to_slot);

            match (idx_from, idx_to) {
                (Some(a), Some(b)) => {
                    p.buttons[a].slot_index = to_slot;
                    p.buttons[b].slot_index = from_slot;
                }
                (Some(a), None) => {
                    p.buttons[a].slot_index = to_slot;
                }
                _ => {}
            }
            p.buttons.sort_by_key(|b| b.slot_index);
            p.clone()
        };
        self.save()?;
        Ok(updated)
    }

    pub fn export_backup_json(&self) -> Result<String, ProfileError> {
        let guard = self.state.read();
        serde_json::to_string_pretty(&*guard)
            .map_err(|e| ProfileError::InvalidJson(e.to_string()))
    }

    pub fn import_backup_json(&self, json: &str) -> Result<ProfilesDiskData, ProfileError> {
        let parsed: ProfilesDiskData =
            serde_json::from_str(json).map_err(|e| ProfileError::InvalidJson(e.to_string()))?;
        if parsed.profiles.is_empty() {
            return Err(ProfileError::InvalidJson(
                "Backup não contém nenhum perfil".into(),
            ));
        }
        {
            let mut guard = self.state.write();
            *guard = parsed;
        }
        self.save()?;
        Ok(self.snapshot())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_profile_button_slots_and_backup() {
        let tmp = std::env::temp_dir().join(format!("sd_prof_{}", uuid::Uuid::new_v4()));
        let mgr = ProfileManager::load_or_init(tmp.clone()).unwrap();
        let active = mgr.get_active_profile();
        assert_eq!(active.id, "tiktok");

        let b1 = SoundButton {
            id: "btn1".into(),
            slot_index: 0,
            sound_id: "snd1".into(),
            label: "Risada".into(),
            icon: "😂".into(),
            color: "#00d2ff".into(),
            image_url: None,
            volume: 1.0,
            looping: false,
            allow_overlap: true,
            trigger_mode: TriggerMode::PlayOnce,
            hotkey: Some("F1".into()),
        };

        mgr.upsert_button("tiktok", b1).unwrap();
        let moved = mgr.move_button_slot("tiktok", 0, 3).unwrap();
        assert_eq!(moved.buttons[0].slot_index, 3);

        let backup = mgr.export_backup_json().unwrap();
        mgr.import_backup_json(&backup).unwrap();

        let _ = fs::remove_dir_all(&tmp);
    }
}
