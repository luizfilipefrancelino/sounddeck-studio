//! Biblioteca local de áudios do SoundDeck Studio.
//!
//! Gerencia importação de arquivos (MP3, WAV, OGG, FLAC, M4A, AAC),
//! cópia para armazenamento local seguro, metadados, categorias personalizadas,
//! favoritos, corte (trim), histórico de reprodução e pesquisa instantânea.

use crate::audio_engine::AudioEngine;
use chrono::Utc;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const SUPPORTED_EXTENSIONS: &[&str] = &["mp3", "wav", "ogg", "flac", "m4a", "aac"];

#[derive(Debug, Error)]
pub enum LibraryError {
    #[error("Formato não suportado: .{0}. Use MP3, WAV, OGG, FLAC, M4A ou AAC.")]
    UnsupportedFormat(String),
    #[error("Arquivo não encontrado: {0}")]
    FileNotFound(String),
    #[error("Erro de E/S: {0}")]
    Io(#[from] std::io::Error),
    #[error("Erro de decodificação: {0}")]
    Decode(String),
    #[error("Som não encontrado: {0}")]
    SoundNotFound(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoundItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub file_path: String,
    pub format: String,
    pub duration_ms: u64,
    pub volume: f32,
    pub trim_start_ms: u64,
    pub trim_end_ms: Option<u64>,
    pub icon: String,
    pub color: String,
    pub category: String,
    pub is_favorite: bool,
    pub play_count: u64,
    pub preload: bool,
    pub source: String,
    pub created_at: String,
    pub waveform: Vec<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub sound_id: String,
    pub sound_name: String,
    pub button_id: Option<String>,
    pub played_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LibraryDiskData {
    sounds: Vec<SoundItem>,
    categories: Vec<String>,
    history: Vec<HistoryEntry>,
}

impl Default for LibraryDiskData {
    fn default() -> Self {
        Self {
            sounds: Vec::new(),
            categories: vec![
                "Memes".into(),
                "Efeitos".into(),
                "Vinhetas".into(),
                "Músicas".into(),
                "Reações".into(),
            ],
            history: Vec::new(),
        }
    }
}

pub struct SoundLibrary {
    data_dir: PathBuf,
    sounds_dir: PathBuf,
    state: RwLock<LibraryDiskData>,
}

impl SoundLibrary {
    pub fn load_or_init(data_dir: PathBuf) -> Result<Self, LibraryError> {
        let sounds_dir = data_dir.join("sounds");
        fs::create_dir_all(&sounds_dir)?;

        let json_path = data_dir.join("library.json");
        let disk_data = if json_path.exists() {
            let raw = fs::read_to_string(&json_path)?;
            serde_json::from_str::<LibraryDiskData>(&raw).unwrap_or_default()
        } else {
            LibraryDiskData::default()
        };

        let lib = Self {
            data_dir,
            sounds_dir,
            state: RwLock::new(disk_data),
        };
        lib.save()?;
        Ok(lib)
    }

    pub fn sounds_dir(&self) -> &Path {
        &self.sounds_dir
    }

    pub fn save(&self) -> Result<(), LibraryError> {
        let json_path = self.data_dir.join("library.json");
        let guard = self.state.read();
        let serialized = serde_json::to_string_pretty(&*guard)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(json_path, serialized)?;
        Ok(())
    }

    /// Importa um arquivo local para a biblioteca (copia para a pasta gerenciada).
    pub fn import_file(
        &self,
        source_path: &Path,
        custom_name: Option<String>,
        category: Option<String>,
        icon: Option<String>,
        color: Option<String>,
        source_label: Option<String>,
    ) -> Result<SoundItem, LibraryError> {
        if !source_path.exists() {
            return Err(LibraryError::FileNotFound(
                source_path.display().to_string(),
            ));
        }

        let ext = source_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();

        if !SUPPORTED_EXTENSIONS.contains(&ext.as_str()) {
            return Err(LibraryError::UnsupportedFormat(ext));
        }

        let id = uuid::Uuid::new_v4().to_string();
        let dest_filename = format!("{}.{}", id, ext);
        let dest_path = self.sounds_dir.join(dest_filename);
        fs::copy(source_path, &dest_path)?;

        let decoded = AudioEngine::decode_file(&dest_path)
            .map_err(|e| LibraryError::Decode(e.to_string()))?;
        let waveform = compute_waveform(&decoded.samples, 48);

        let default_name = source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Novo Som")
            .to_string();

        let item = SoundItem {
            id,
            name: custom_name.unwrap_or(default_name),
            description: String::new(),
            file_path: dest_path.to_string_lossy().to_string(),
            format: ext.to_uppercase(),
            duration_ms: decoded.duration_ms,
            volume: 1.0,
            trim_start_ms: 0,
            trim_end_ms: None,
            icon: icon.unwrap_or_else(|| "🔊".into()),
            color: color.unwrap_or_else(|| "#00d2ff".into()),
            category: category.unwrap_or_else(|| "Efeitos".into()),
            is_favorite: false,
            play_count: 0,
            preload: true,
            source: source_label.unwrap_or_else(|| "Arquivo Local".into()),
            created_at: Utc::now().to_rfc3339(),
            waveform,
        };

        {
            let mut guard = self.state.write();
            if !guard.categories.contains(&item.category) {
                guard.categories.push(item.category.clone());
            }
            guard.sounds.insert(0, item.clone());
        }
        self.save()?;
        Ok(item)
    }

    pub fn list_sounds(&self) -> Vec<SoundItem> {
        self.state.read().sounds.clone()
    }

    pub fn get_sound(&self, id: &str) -> Option<SoundItem> {
        self.state
            .read()
            .sounds
            .iter()
            .find(|s| s.id == id)
            .cloned()
    }

    pub fn search_sounds(
        &self,
        query: &str,
        category: Option<&str>,
        only_favorites: bool,
    ) -> Vec<SoundItem> {
        let q = query.trim().to_lowercase();
        self.state
            .read()
            .sounds
            .iter()
            .filter(|s| {
                if only_favorites && !s.is_favorite {
                    return false;
                }
                if let Some(cat) = category {
                    if !cat.is_empty() && cat != "Todas" && s.category != cat {
                        return false;
                    }
                }
                if q.is_empty() {
                    return true;
                }
                s.name.to_lowercase().contains(&q)
                    || s.description.to_lowercase().contains(&q)
                    || s.category.to_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_sound(
        &self,
        id: &str,
        name: Option<String>,
        description: Option<String>,
        volume: Option<f32>,
        trim_start_ms: Option<u64>,
        trim_end_ms: Option<Option<u64>>,
        icon: Option<String>,
        color: Option<String>,
        category: Option<String>,
        is_favorite: Option<bool>,
        preload: Option<bool>,
    ) -> Result<SoundItem, LibraryError> {
        let updated = {
            let mut guard = self.state.write();
            if let Some(ref cat) = category {
                if !cat.trim().is_empty() && !guard.categories.contains(cat) {
                    guard.categories.push(cat.clone());
                }
            }
            let item = guard
                .sounds
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or_else(|| LibraryError::SoundNotFound(id.to_string()))?;

            if let Some(v) = name {
                item.name = v;
            }
            if let Some(v) = description {
                item.description = v;
            }
            if let Some(v) = volume {
                item.volume = v.clamp(0.0, 2.0);
            }
            if let Some(v) = trim_start_ms {
                item.trim_start_ms = v.min(item.duration_ms.saturating_sub(50));
            }
            if let Some(v) = trim_end_ms {
                item.trim_end_ms = v.map(|end| end.clamp(item.trim_start_ms + 50, item.duration_ms));
            }
            if let Some(v) = icon {
                item.icon = v;
            }
            if let Some(v) = color {
                item.color = v;
            }
            if let Some(v) = category {
                item.category = v;
            }
            if let Some(v) = is_favorite {
                item.is_favorite = v;
            }
            if let Some(v) = preload {
                item.preload = v;
            }
            item.clone()
        };
        self.save()?;
        Ok(updated)
    }

    pub fn delete_sound(&self, id: &str) -> Result<(), LibraryError> {
        let removed = {
            let mut guard = self.state.write();
            let pos = guard
                .sounds
                .iter()
                .position(|s| s.id == id)
                .ok_or_else(|| LibraryError::SoundNotFound(id.to_string()))?;
            guard.sounds.remove(pos)
        };
        let path = Path::new(&removed.file_path);
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        self.save()?;
        Ok(())
    }

    pub fn list_categories(&self) -> Vec<String> {
        self.state.read().categories.clone()
    }

    pub fn add_category(&self, name: &str) -> Result<Vec<String>, LibraryError> {
        let clean = name.trim().to_string();
        if !clean.is_empty() {
            let mut guard = self.state.write();
            if !guard.categories.contains(&clean) {
                guard.categories.push(clean);
            }
        }
        self.save()?;
        Ok(self.list_categories())
    }

    pub fn record_play(&self, sound_id: &str, button_id: Option<String>) {
        let mut guard = self.state.write();
        let mut sound_name = String::new();
        if let Some(s) = guard.sounds.iter_mut().find(|s| s.id == sound_id) {
            s.play_count += 1;
            sound_name = s.name.clone();
        }
        if !sound_name.is_empty() {
            guard.history.insert(
                0,
                HistoryEntry {
                    sound_id: sound_id.to_string(),
                    sound_name,
                    button_id,
                    played_at: Utc::now().to_rfc3339(),
                },
            );
            guard.history.truncate(50);
        }
        drop(guard);
        let _ = self.save();
    }

    pub fn get_history(&self) -> Vec<HistoryEntry> {
        self.state.read().history.clone()
    }
}

fn compute_waveform(stereo: &[f32], bars: usize) -> Vec<f32> {
    if stereo.is_empty() || bars == 0 {
        return vec![0.1; bars];
    }
    let frames = stereo.len() / 2;
    let chunk = (frames / bars).max(1);
    let mut out = Vec::with_capacity(bars);
    let mut max_val = 0.001f32;

    for b in 0..bars {
        let start = b * chunk;
        let end = ((b + 1) * chunk).min(frames);
        let mut peak = 0.0f32;
        for f in start..end {
            let l = stereo[f * 2].abs();
            let r = stereo[f * 2 + 1].abs();
            peak = peak.max(l.max(r));
        }
        max_val = max_val.max(peak);
        out.push(peak);
    }

    for v in &mut out {
        *v = (*v / max_val).clamp(0.05, 1.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_test_wav(path: &Path) {
        // WAV PCM 16-bit mono 8000 Hz com 800 amostras (~100 ms)
        let num_samples: u32 = 800;
        let data_size: u32 = num_samples * 2;
        let file_size: u32 = 36 + data_size;
        let mut bytes = Vec::with_capacity((44 + data_size) as usize);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&file_size.to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&8000u32.to_le_bytes());
        bytes.extend_from_slice(&16000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        for i in 0..num_samples {
            let s = ((i as f32 * 0.1).sin() * 12000.0) as i16;
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn test_import_search_and_delete_sound() {
        let tmp = std::env::temp_dir().join(format!("sd_lib_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let wav_path = tmp.join("teste_risada.wav");
        write_test_wav(&wav_path);

        let lib = SoundLibrary::load_or_init(tmp.join("data")).unwrap();
        let item = lib
            .import_file(&wav_path, None, Some("Memes".into()), None, None, None)
            .unwrap();
        assert_eq!(item.name, "teste_risada");
        assert_eq!(item.format, "WAV");
        assert!(!item.waveform.is_empty());

        let found = lib.search_sounds("risada", Some("Memes"), false);
        assert_eq!(found.len(), 1);

        lib.update_sound(
            &item.id,
            Some("Risada Épica".into()),
            None,
            Some(0.8),
            None,
            None,
            None,
            None,
            None,
            Some(true),
            None,
        )
        .unwrap();

        let favs = lib.search_sounds("", None, true);
        assert_eq!(favs.len(), 1);
        assert_eq!(favs[0].name, "Risada Épica");

        lib.delete_sound(&item.id).unwrap();
        assert!(lib.list_sounds().is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }
}
