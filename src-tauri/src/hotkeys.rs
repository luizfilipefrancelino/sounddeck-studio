//! Sistema de atalhos globais de teclado (Hotkeys) do SoundDeck Studio.
//!
//! Permite disparar efeitos sonoros com teclas como F1..F12, Ctrl+Shift+1, etc.
//! mesmo quando o aplicativo está minimizado ou em segundo plano durante a live.

use crate::profiles::SoundButton;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum HotkeyError {
    #[error("Atalho inválido: '{0}'. Use formatos como F1, Ctrl+Shift+1, Alt+R.")]
    InvalidFormat(String),
    #[error("Conflito de atalho: '{0}' já está em uso por outro botão neste perfil.")]
    ConflictInProfile(String),
    #[error("Não foi possível registrar o atalho '{0}' no sistema (pode estar em uso por outro aplicativo): {1}")]
    SystemRegistrationFailed(String, String),
    #[error("Gerenciador de atalhos globais indisponível: {0}")]
    ManagerUnavailable(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotkeyBindingInfo {
    pub hotkey: String,
    pub button_id: String,
    pub label: String,
    pub registered: bool,
    pub error: Option<String>,
}

pub struct HotkeyService {
    manager: Option<GlobalHotKeyManager>,
    registered: Mutex<Vec<HotKey>>,
    id_to_button: Arc<Mutex<HashMap<u32, String>>>,
}

// GlobalHotKeyManager no Windows usa HWND/Win32 RegisterHotKey na thread principal.
unsafe impl Send for HotkeyService {}
unsafe impl Sync for HotkeyService {}

impl HotkeyService {
    pub fn new() -> Result<Self, HotkeyError> {
        let manager = GlobalHotKeyManager::new()
            .map_err(|e| HotkeyError::ManagerUnavailable(e.to_string()))?;

        Ok(Self {
            manager: Some(manager),
            registered: Mutex::new(Vec::new()),
            id_to_button: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Cria uma instância sem registrador de SO (útil para testes unitários headless).
    #[cfg(test)]
    pub fn new_noop() -> Self {
        Self {
            manager: None,
            registered: Mutex::new(Vec::new()),
            id_to_button: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Valida a sintaxe de um atalho e verifica conflitos na lista de botões.
    pub fn validate_hotkey(
        hotkey_str: &str,
        current_button_id: Option<&str>,
        buttons: &[SoundButton],
    ) -> Result<String, HotkeyError> {
        let normalized = normalize_hotkey_string(hotkey_str);
        if normalized.is_empty() {
            return Err(HotkeyError::InvalidFormat(hotkey_str.to_string()));
        }
        HotKey::from_str(&normalized)
            .map_err(|_| HotkeyError::InvalidFormat(hotkey_str.to_string()))?;

        for btn in buttons {
            if Some(btn.id.as_str()) == current_button_id {
                continue;
            }
            if let Some(ref existing) = btn.hotkey {
                if normalize_hotkey_string(existing).eq_ignore_ascii_case(&normalized) {
                    return Err(HotkeyError::ConflictInProfile(normalized));
                }
            }
        }
        Ok(normalized)
    }

    /// Re-registra todos os atalhos do perfil ativo, evitando conflitos.
    pub fn sync_profile_hotkeys(&self, buttons: &[SoundButton]) -> Vec<HotkeyBindingInfo> {
        self.clear_all();

        let mut results = Vec::new();
        let mut seen = std::collections::HashSet::new();

        let Some(ref manager) = self.manager else {
            return results;
        };

        let mut reg_guard = self.registered.lock();
        let mut map_guard = self.id_to_button.lock();

        for btn in buttons {
            let Some(ref raw_hk) = btn.hotkey else {
                continue;
            };
            let norm = normalize_hotkey_string(raw_hk);
            if norm.is_empty() {
                continue;
            }

            if !seen.insert(norm.to_uppercase()) {
                results.push(HotkeyBindingInfo {
                    hotkey: norm,
                    button_id: btn.id.clone(),
                    label: btn.label.clone(),
                    registered: false,
                    error: Some("Conflito interno no perfil".into()),
                });
                continue;
            }

            match HotKey::from_str(&norm) {
                Ok(hk) => match manager.register(hk) {
                    Ok(_) => {
                        map_guard.insert(hk.id(), btn.id.clone());
                        reg_guard.push(hk);
                        results.push(HotkeyBindingInfo {
                            hotkey: norm,
                            button_id: btn.id.clone(),
                            label: btn.label.clone(),
                            registered: true,
                            error: None,
                        });
                    }
                    Err(err) => {
                        results.push(HotkeyBindingInfo {
                            hotkey: norm,
                            button_id: btn.id.clone(),
                            label: btn.label.clone(),
                            registered: false,
                            error: Some(format!("Em uso por outro aplicativo ({})", err)),
                        });
                    }
                },
                Err(_) => {
                    results.push(HotkeyBindingInfo {
                        hotkey: norm,
                        button_id: btn.id.clone(),
                        label: btn.label.clone(),
                        registered: false,
                        error: Some("Formato de tecla inválido".into()),
                    });
                }
            }
        }

        results
    }

    pub fn clear_all(&self) {
        let mut reg_guard = self.registered.lock();
        if let Some(ref manager) = self.manager {
            for hk in reg_guard.drain(..) {
                let _ = manager.unregister(hk);
            }
        } else {
            reg_guard.clear();
        }
        self.id_to_button.lock().clear();
    }

    /// Inicia o loop de escuta de eventos globais em uma thread dedicada.
    pub fn start_listener<F>(&self, on_trigger: F)
    where
        F: Fn(String, bool) + Send + 'static,
    {
        let map = Arc::clone(&self.id_to_button);
        std::thread::spawn(move || {
            let receiver = GlobalHotKeyEvent::receiver();
            while let Ok(event) = receiver.recv() {
                let button_id = { map.lock().get(&event.id).cloned() };
                if let Some(btn_id) = button_id {
                    let is_pressed = event.state == HotKeyState::Pressed;
                    on_trigger(btn_id, is_pressed);
                }
            }
        });
    }
}

pub fn normalize_hotkey_string(raw: &str) -> String {
    raw.split('+')
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .map(|part| match part.to_lowercase().as_str() {
            "ctrl" | "control" => "Control".to_string(),
            "alt" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "win" | "super" | "meta" => "Super".to_string(),
            other => {
                if other.len() == 1 {
                    other.to_uppercase()
                } else if other.starts_with('f') && other[1..].chars().all(|c| c.is_ascii_digit()) {
                    other.to_uppercase()
                } else {
                    let mut chars = other.chars();
                    match chars.next() {
                        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                        None => String::new(),
                    }
                }
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::TriggerMode;

    #[test]
    fn test_hotkey_normalization_and_conflict_detection() {
        assert_eq!(normalize_hotkey_string("ctrl + shift + 1"), "Control+Shift+1");
        assert_eq!(normalize_hotkey_string("f1"), "F1");

        let buttons = vec![SoundButton {
            id: "b1".into(),
            slot_index: 0,
            sound_id: "s1".into(),
            label: "Risada".into(),
            icon: "😂".into(),
            color: "#00d2ff".into(),
            image_url: None,
            volume: 1.0,
            looping: false,
            allow_overlap: true,
            trigger_mode: TriggerMode::PlayOnce,
            hotkey: Some("F1".into()),
        }];

        assert!(HotkeyService::validate_hotkey("F2", Some("b2"), &buttons).is_ok());
        assert!(matches!(
            HotkeyService::validate_hotkey("f1", Some("b2"), &buttons),
            Err(HotkeyError::ConflictInProfile(_))
        ));
        // Mesmo botão pode manter sua própria tecla
        assert!(HotkeyService::validate_hotkey("F1", Some("b1"), &buttons).is_ok());
    }
}
