pub mod audio_engine;
pub mod audio_output;
pub mod deck_server;
pub mod hotkeys;
pub mod myinstants_explorer;
pub mod profiles;
pub mod settings;
pub mod sound_library;
pub mod virtual_audio;

use audio_engine::{AudioEngine, MixerSnapshot, OutputRole};
use audio_output::{AudioDeviceInfo, AudioOutputManager, AudioRoutingStatus, OutputStreamStatus};
use deck_server::{DeckServer, DeckServerInfo, DetectedDeckController, DEFAULT_DECK_PORT};
use directories::ProjectDirs;
use hotkeys::{HotkeyBindingInfo, HotkeyService};
use myinstants_explorer::{MyInstantsExplorer, MyInstantsSearchResult};
use profiles::{DeckProfile, ProfileManager, ProfilesDiskData, SoundButton, TriggerMode};
use settings::{AppSettings, SettingsManager};
use sound_library::{HistoryEntry, SoundItem, SoundLibrary};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use virtual_audio::ObsSetupStep;

pub struct AppState {
    pub data_dir: PathBuf,
    pub engine: Arc<AudioEngine>,
    pub output: Arc<AudioOutputManager>,
    pub library: Arc<SoundLibrary>,
    pub profiles: Arc<ProfileManager>,
    pub settings: Arc<SettingsManager>,
    pub hotkeys: Arc<HotkeyService>,
    pub myinstants: Arc<MyInstantsExplorer>,
    pub deck_server: Arc<DeckServer>,
}

fn resolve_data_dir() -> PathBuf {
    if let Some(proj) = ProjectDirs::from("com", "SoundDeck", "SoundDeckStudio") {
        proj.data_local_dir().to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("sounddeck_data")
    }
}

fn trigger_button_action(
    engine: &AudioEngine,
    library: &SoundLibrary,
    profiles: &ProfileManager,
    button_id: &str,
    pressed: bool,
) -> Result<bool, String> {
    let profile = profiles.get_active_profile();
    let Some(btn) = profile.buttons.iter().find(|b| b.id == button_id).cloned() else {
        return Err(format!("Botão não encontrado: {}", button_id));
    };

    if !pressed {
        if btn.trigger_mode == TriggerMode::Hold {
            engine.stop_button(&btn.id);
        }
        return Ok(false);
    }

    if btn.trigger_mode == TriggerMode::Toggle && engine.is_button_playing(&btn.id) {
        engine.stop_button(&btn.id);
        return Ok(false);
    }

    let Some(sound) = library.get_sound(&btn.sound_id) else {
        return Err("Áudio vinculado a este botão não foi encontrado na biblioteca.".into());
    };

    let decoded = engine
        .load_or_get(&sound.id, Path::new(&sound.file_path))
        .map_err(|e| e.to_string())?;

    let effective_vol = (sound.volume * btn.volume).clamp(0.0, 2.0);
    engine.play(
        &sound.id,
        Some(btn.id.clone()),
        decoded,
        effective_vol,
        btn.looping,
        sound.trim_start_ms,
        sound.trim_end_ms,
        false,
        btn.allow_overlap,
    );
    library.record_play(&sound.id, Some(btn.id));
    Ok(true)
}

#[tauri::command]
fn get_mixer_snapshot(state: State<'_, AppState>) -> MixerSnapshot {
    state.engine.snapshot()
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn update_mixer(
    state: State<'_, AppState>,
    master_volume: Option<f32>,
    monitor_volume: Option<f32>,
    live_volume: Option<f32>,
    live_gain: Option<f32>,
    balance: Option<f32>,
    monitor_muted: Option<bool>,
    live_muted: Option<bool>,
) -> Result<MixerSnapshot, String> {
    state.engine.update_mixer_params(
        master_volume,
        monitor_volume,
        live_volume,
        live_gain,
        balance,
        monitor_muted,
        live_muted,
    );
    state
        .settings
        .update(|s| {
            if let Some(v) = master_volume {
                s.master_volume = v;
            }
            if let Some(v) = monitor_volume {
                s.monitor_volume = v;
            }
            if let Some(v) = live_volume {
                s.live_volume = v;
            }
            if let Some(v) = live_gain {
                s.live_gain = v;
            }
            if let Some(v) = balance {
                s.balance = v;
            }
            if let Some(m) = monitor_muted {
                s.monitor_muted = m;
            }
            if let Some(m) = live_muted {
                s.live_muted = m;
            }
        })
        .map_err(|e| e.to_string())?;

    Ok(state.engine.snapshot())
}

#[tauri::command]
fn play_button(state: State<'_, AppState>, button_id: String) -> Result<bool, String> {
    trigger_button_action(&state.engine, &state.library, &state.profiles, &button_id, true)
}

#[tauri::command]
fn release_button(state: State<'_, AppState>, button_id: String) -> Result<bool, String> {
    trigger_button_action(&state.engine, &state.library, &state.profiles, &button_id, false)
}

#[tauri::command]
fn stop_button(state: State<'_, AppState>, button_id: String) {
    state.engine.stop_button(&button_id);
}

#[tauri::command]
fn preview_sound(state: State<'_, AppState>, sound_id: String) -> Result<String, String> {
    let sound = state
        .library
        .get_sound(&sound_id)
        .ok_or_else(|| "Som não encontrado".to_string())?;
    let decoded = state
        .engine
        .load_or_get(&sound.id, Path::new(&sound.file_path))
        .map_err(|e| e.to_string())?;
    let voice_id = state.engine.play(
        &sound.id,
        None,
        decoded,
        sound.volume,
        false,
        sound.trim_start_ms,
        sound.trim_end_ms,
        true, // Apenas Monitoramento
        false,
    );
    Ok(voice_id)
}

#[tauri::command]
fn play_sound(state: State<'_, AppState>, sound_id: String) -> Result<String, String> {
    let sound = state
        .library
        .get_sound(&sound_id)
        .ok_or_else(|| "Som não encontrado".to_string())?;
    let decoded = state
        .engine
        .load_or_get(&sound.id, Path::new(&sound.file_path))
        .map_err(|e| e.to_string())?;
    let voice_id = state.engine.play(
        &sound.id,
        None,
        decoded,
        sound.volume,
        false,
        sound.trim_start_ms,
        sound.trim_end_ms,
        false,
        true,
    );
    state.library.record_play(&sound.id, None);
    Ok(voice_id)
}

#[tauri::command]
fn stop_all(state: State<'_, AppState>) {
    state.engine.stop_all();
}

#[tauri::command]
fn test_audio_output(state: State<'_, AppState>, target: Option<String>) -> String {
    let role = match target.as_deref() {
        Some("monitor") => Some(OutputRole::Monitor),
        Some("live") => Some(OutputRole::Live),
        _ => None,
    };
    state.engine.play_test_tone(role)
}

#[tauri::command]
fn list_audio_devices() -> Vec<AudioDeviceInfo> {
    AudioOutputManager::list_output_devices()
}

#[tauri::command]
fn get_audio_routing(state: State<'_, AppState>) -> AudioRoutingStatus {
    state.output.status()
}

#[tauri::command]
fn set_monitor_device(
    state: State<'_, AppState>,
    device_name: Option<String>,
) -> Result<OutputStreamStatus, String> {
    let status = state
        .output
        .set_monitor_device(device_name.clone())
        .map_err(|e| e.to_string())?;
    let _ = state.settings.update(|s| {
        s.monitor_device = device_name;
    });
    Ok(status)
}

#[tauri::command]
fn set_live_device(
    state: State<'_, AppState>,
    device_name: Option<String>,
) -> Result<OutputStreamStatus, String> {
    let status = state
        .output
        .set_live_device(device_name.clone())
        .map_err(|e| e.to_string())?;
    let _ = state.settings.update(|s| {
        s.live_device = device_name;
    });
    Ok(status)
}

#[tauri::command]
fn set_latency_frames(state: State<'_, AppState>, frames: u32) -> AudioRoutingStatus {
    let status = state.output.apply_latency(frames);
    let _ = state.settings.update(|s| {
        s.latency_frames = frames;
    });
    status
}

#[tauri::command]
fn get_obs_setup_steps() -> Vec<ObsSetupStep> {
    virtual_audio::get_obs_setup_guide()
}

#[tauri::command]
fn list_sounds(state: State<'_, AppState>) -> Vec<SoundItem> {
    state.library.list_sounds()
}

#[tauri::command]
fn search_sounds(
    state: State<'_, AppState>,
    query: String,
    category: Option<String>,
    only_favorites: bool,
) -> Vec<SoundItem> {
    state
        .library
        .search_sounds(&query, category.as_deref(), only_favorites)
}

#[tauri::command]
fn import_sound_files(
    state: State<'_, AppState>,
    paths: Vec<String>,
    category: Option<String>,
    auto_add_buttons: bool,
) -> Result<Vec<SoundItem>, String> {
    let mut imported = Vec::new();
    let active_profile = state.profiles.get_active_profile();

    for p in paths {
        let item = state
            .library
            .import_file(Path::new(&p), None, category.clone(), None, None, None)
            .map_err(|e| e.to_string())?;

        let _ = state
            .engine
            .preload(&item.id, Path::new(&item.file_path));

        if auto_add_buttons {
            let slot = state.profiles.next_free_slot(&active_profile.id);
            let btn = SoundButton {
                id: uuid::Uuid::new_v4().to_string(),
                slot_index: slot,
                sound_id: item.id.clone(),
                label: item.name.clone(),
                icon: item.icon.clone(),
                color: item.color.clone(),
                image_url: None,
                volume: 1.0,
                looping: false,
                allow_overlap: true,
                trigger_mode: TriggerMode::Toggle,
                hotkey: None,
            };
            let _ = state.profiles.upsert_button(&active_profile.id, btn);
        }

        imported.push(item);
    }

    Ok(imported)
}

#[tauri::command]
fn pick_and_import_sounds(
    state: State<'_, AppState>,
    category: Option<String>,
    auto_add_buttons: bool,
) -> Result<Vec<SoundItem>, String> {
    let files = rfd::FileDialog::new()
        .add_filter(
            "Arquivos de Áudio",
            &["mp3", "wav", "ogg", "flac", "m4a", "aac"],
        )
        .set_title("Importar Efeitos Sonoros")
        .pick_files();

    let Some(paths) = files else {
        return Ok(Vec::new());
    };

    let str_paths: Vec<String> = paths
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();

    import_sound_files(state, str_paths, category, auto_add_buttons)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn update_sound(
    state: State<'_, AppState>,
    id: String,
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
) -> Result<SoundItem, String> {
    state
        .library
        .update_sound(
            &id,
            name,
            description,
            volume,
            trim_start_ms,
            trim_end_ms,
            icon,
            color,
            category,
            is_favorite,
            preload,
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_sound(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.engine.stop_sound(&id);
    state.engine.evict_cache(&id);
    state.profiles.remove_buttons_by_sound(&id);
    state.library.delete_sound(&id).map_err(|e| e.to_string())?;
    let active = state.profiles.get_active_profile();
    state.hotkeys.sync_profile_hotkeys(&active.buttons);
    Ok(())
}

#[tauri::command]
fn list_categories(state: State<'_, AppState>) -> Vec<String> {
    state.library.list_categories()
}

#[tauri::command]
fn add_category(state: State<'_, AppState>, name: String) -> Result<Vec<String>, String> {
    state.library.add_category(&name).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_history(state: State<'_, AppState>) -> Vec<HistoryEntry> {
    state.library.get_history()
}

#[tauri::command]
fn get_profiles_snapshot(state: State<'_, AppState>) -> ProfilesDiskData {
    state.profiles.snapshot()
}

#[tauri::command]
fn set_active_profile(state: State<'_, AppState>, profile_id: String) -> Result<DeckProfile, String> {
    let profile = state
        .profiles
        .set_active_profile(&profile_id)
        .map_err(|e| e.to_string())?;
    state.hotkeys.sync_profile_hotkeys(&profile.buttons);
    Ok(profile)
}

#[tauri::command]
fn create_profile(
    state: State<'_, AppState>,
    name: String,
    description: String,
    icon: String,
    accent_color: String,
    grid_cols: usize,
    grid_rows: usize,
) -> Result<DeckProfile, String> {
    let profile = state
        .profiles
        .create_profile(name, description, icon, accent_color, grid_cols, grid_rows)
        .map_err(|e| e.to_string())?;
    state.hotkeys.sync_profile_hotkeys(&profile.buttons);
    Ok(profile)
}

#[tauri::command]
fn update_grid_size(
    state: State<'_, AppState>,
    profile_id: String,
    grid_cols: usize,
    grid_rows: usize,
) -> Result<DeckProfile, String> {
    state
        .profiles
        .update_grid_size(&profile_id, grid_cols, grid_rows)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_profile(state: State<'_, AppState>, profile_id: String) -> Result<ProfilesDiskData, String> {
    let snap = state
        .profiles
        .delete_profile(&profile_id)
        .map_err(|e| e.to_string())?;
    let active = state.profiles.get_active_profile();
    state.hotkeys.sync_profile_hotkeys(&active.buttons);
    Ok(snap)
}

#[tauri::command]
fn upsert_button(
    state: State<'_, AppState>,
    profile_id: String,
    button: SoundButton,
) -> Result<DeckProfile, String> {
    let current = state.profiles.get_active_profile();
    if let Some(ref hk) = button.hotkey {
        if !hk.trim().is_empty() {
            HotkeyService::validate_hotkey(hk, Some(&button.id), &current.buttons)
                .map_err(|e| e.to_string())?;
        }
    }

    let updated = state
        .profiles
        .upsert_button(&profile_id, button)
        .map_err(|e| e.to_string())?;
    state.hotkeys.sync_profile_hotkeys(&updated.buttons);
    Ok(updated)
}

#[tauri::command]
fn assign_sound_to_slot(
    state: State<'_, AppState>,
    profile_id: String,
    sound_id: String,
    slot_index: Option<usize>,
) -> Result<DeckProfile, String> {
    let sound = state
        .library
        .get_sound(&sound_id)
        .ok_or_else(|| "Som não encontrado".to_string())?;
    let slot = slot_index.unwrap_or_else(|| state.profiles.next_free_slot(&profile_id));
    let btn = SoundButton {
        id: uuid::Uuid::new_v4().to_string(),
        slot_index: slot,
        sound_id: sound.id,
        label: sound.name,
        icon: sound.icon,
        color: sound.color,
        image_url: None,
        volume: 1.0,
        looping: false,
        allow_overlap: true,
        trigger_mode: TriggerMode::Toggle,
        hotkey: None,
    };
    let updated = state
        .profiles
        .upsert_button(&profile_id, btn)
        .map_err(|e| e.to_string())?;
    state.hotkeys.sync_profile_hotkeys(&updated.buttons);
    Ok(updated)
}

#[tauri::command]
fn remove_button(
    state: State<'_, AppState>,
    profile_id: String,
    button_id: String,
) -> Result<DeckProfile, String> {
    state.engine.stop_button(&button_id);
    let updated = state
        .profiles
        .remove_button(&profile_id, &button_id)
        .map_err(|e| e.to_string())?;
    state.hotkeys.sync_profile_hotkeys(&updated.buttons);
    Ok(updated)
}

#[tauri::command]
fn move_button_slot(
    state: State<'_, AppState>,
    profile_id: String,
    from_slot: usize,
    to_slot: usize,
) -> Result<DeckProfile, String> {
    state
        .profiles
        .move_button_slot(&profile_id, from_slot, to_slot)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn export_backup(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let json = state
        .profiles
        .export_backup_json()
        .map_err(|e| e.to_string())?;
    let file = rfd::FileDialog::new()
        .add_filter("Backup SoundDeck", &["json"])
        .set_file_name("sounddeck-backup.json")
        .save_file();
    if let Some(path) = file {
        std::fs::write(&path, json).map_err(|e| e.to_string())?;
        return Ok(Some(path.to_string_lossy().to_string()));
    }
    Ok(None)
}

#[tauri::command]
fn import_backup(state: State<'_, AppState>) -> Result<Option<ProfilesDiskData>, String> {
    let file = rfd::FileDialog::new()
        .add_filter("Backup SoundDeck", &["json"])
        .pick_file();
    let Some(path) = file else {
        return Ok(None);
    };
    let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let snap = state
        .profiles
        .import_backup_json(&raw)
        .map_err(|e| e.to_string())?;
    let active = state.profiles.get_active_profile();
    state.hotkeys.sync_profile_hotkeys(&active.buttons);
    Ok(Some(snap))
}

#[tauri::command]
fn sync_hotkeys(state: State<'_, AppState>) -> Vec<HotkeyBindingInfo> {
    let active = state.profiles.get_active_profile();
    state.hotkeys.sync_profile_hotkeys(&active.buttons)
}

#[tauri::command]
fn validate_hotkey(
    state: State<'_, AppState>,
    hotkey: String,
    button_id: Option<String>,
) -> Result<String, String> {
    let active = state.profiles.get_active_profile();
    HotkeyService::validate_hotkey(&hotkey, button_id.as_deref(), &active.buttons)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn myinstants_search(
    state: State<'_, AppState>,
    query: String,
) -> Result<MyInstantsSearchResult, String> {
    state.myinstants.search(&query).map_err(|e| e.to_string())
}

#[tauri::command]
fn myinstants_preview(state: State<'_, AppState>, audio_url: String) -> Result<(), String> {
    let temp_dir = state.data_dir.join("tmp_preview");
    let path = state
        .myinstants
        .download_to_temp(&audio_url, &temp_dir)
        .map_err(|e| e.to_string())?;
    let decoded = AudioEngine::decode_file(&path).map_err(|e| e.to_string())?;
    state.engine.play(
        "__myinstants_preview__",
        None,
        Arc::new(decoded),
        0.9,
        false,
        0,
        None,
        true, // Apenas Monitoramento
        false,
    );
    let _ = std::fs::remove_file(path);
    Ok(())
}

#[tauri::command]
fn myinstants_import(
    state: State<'_, AppState>,
    name: String,
    audio_url: String,
    color: Option<String>,
    auto_add_button: bool,
) -> Result<SoundItem, String> {
    let temp_dir = state.data_dir.join("tmp_import");
    let path = state
        .myinstants
        .download_to_temp(&audio_url, &temp_dir)
        .map_err(|e| e.to_string())?;

    let item = state
        .library
        .import_file(
            &path,
            Some(name),
            Some("Memes".into()),
            Some("🎭".into()),
            color,
            Some("MyInstants".into()),
        )
        .map_err(|e| e.to_string())?;

    let _ = std::fs::remove_file(path);
    let _ = state.engine.preload(&item.id, Path::new(&item.file_path));

    if auto_add_button {
        let active = state.profiles.get_active_profile();
        let slot = state.profiles.next_free_slot(&active.id);
        let btn = SoundButton {
            id: uuid::Uuid::new_v4().to_string(),
            slot_index: slot,
            sound_id: item.id.clone(),
            label: item.name.clone(),
            icon: item.icon.clone(),
            color: item.color.clone(),
            image_url: None,
            volume: 1.0,
            looping: false,
            allow_overlap: true,
            trigger_mode: TriggerMode::Toggle,
            hotkey: None,
        };
        let _ = state.profiles.upsert_button(&active.id, btn);
    }

    Ok(item)
}

#[tauri::command]
fn myinstants_open_browser(url: Option<String>) -> Result<(), String> {
    MyInstantsExplorer::open_in_browser(url.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.settings.get()
}

#[derive(serde::Serialize)]
struct DeckIntegrationPayload {
    server: DeckServerInfo,
    controllers: Vec<DetectedDeckController>,
}

#[tauri::command]
fn get_deck_integration_info(state: State<'_, AppState>) -> DeckIntegrationPayload {
    DeckIntegrationPayload {
        server: state.deck_server.info(),
        controllers: deck_server::detect_connected_decks(),
    }
}

#[tauri::command]
fn open_web_deck(state: State<'_, AppState>) -> Result<(), String> {
    let url = state.deck_server.info().web_deck_url;
    open::that(url).map_err(|e| e.to_string())
}

#[tauri::command]
fn update_settings(
    state: State<'_, AppState>,
    minimize_to_tray: Option<bool>,
    auto_start_windows: Option<bool>,
) -> Result<AppSettings, String> {
    if let Some(auto) = auto_start_windows {
        SettingsManager::apply_windows_autostart(auto).map_err(|e| e.to_string())?;
    }
    state
        .settings
        .update(|s| {
            if let Some(m) = minimize_to_tray {
                s.minimize_to_tray = m;
            }
            if let Some(a) = auto_start_windows {
                s.auto_start_windows = a;
            }
        })
        .map_err(|e| e.to_string())
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "Abrir SoundDeck Studio", true, None::<&str>)?;
    let stop_item = MenuItem::with_id(app, "stop_all", "Parar Todos os Sons", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &stop_item, &quit_item])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("SoundDeck Studio — Soundboard para Lives")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
            "stop_all" => {
                if let Some(st) = app.try_state::<AppState>() {
                    st.engine.stop_all();
                }
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let data_dir = resolve_data_dir();
    let engine = Arc::new(AudioEngine::new());
    let output = Arc::new(AudioOutputManager::new(Arc::clone(&engine)));
    let library = Arc::new(
        SoundLibrary::load_or_init(data_dir.clone()).expect("Falha ao inicializar biblioteca"),
    );
    let profiles = Arc::new(
        ProfileManager::load_or_init(data_dir.clone()).expect("Falha ao inicializar perfis"),
    );
    let settings = Arc::new(
        SettingsManager::load_or_init(data_dir.clone()).expect("Falha ao inicializar configurações"),
    );
    let hotkeys = Arc::new(HotkeyService::new().expect("Falha ao inicializar hotkeys"));
    let myinstants = Arc::new(MyInstantsExplorer::new());

    // Aplica configurações iniciais no mixer e dispositivos
    let cfg = settings.get();
    engine.update_mixer_params(
        Some(cfg.master_volume),
        Some(cfg.monitor_volume),
        Some(cfg.live_volume),
        Some(cfg.live_gain),
        Some(cfg.balance),
        Some(cfg.monitor_muted),
        Some(cfg.live_muted),
    );
    output.set_latency_frames(cfg.latency_frames);
    let _ = output.set_monitor_device(cfg.monitor_device.clone());

    let live_target = cfg
        .live_device
        .clone()
        .or_else(AudioOutputManager::find_preferred_virtual_device);
    if let Some(dev_name) = live_target {
        if output.set_live_device(Some(dev_name.clone())).is_ok() {
            let _ = settings.update(|s| {
                if s.live_device.is_none() {
                    s.live_device = Some(dev_name);
                }
            });
        }
    }

    // Pré-carrega em background os áudios marcados para carregamento rápido
    {
        let eng = Arc::clone(&engine);
        let lib = Arc::clone(&library);
        std::thread::spawn(move || {
            for s in lib.list_sounds().into_iter().filter(|s| s.preload) {
                let _ = eng.preload(&s.id, Path::new(&s.file_path));
            }
        });
    }

    let active_profile = profiles.get_active_profile();
    hotkeys.sync_profile_hotkeys(&active_profile.buttons);

    let deck_server = Arc::new(DeckServer::start(
        DEFAULT_DECK_PORT,
        Arc::clone(&engine),
        Arc::clone(&library),
        Arc::clone(&profiles),
    ));

    let app_state = AppState {
        data_dir,
        engine,
        output,
        library,
        profiles,
        settings,
        hotkeys,
        myinstants,
        deck_server,
    };

    tauri::Builder::default()
        .manage(app_state)
        .setup(|app| {
            setup_tray(app.handle())?;

            let handle = app.handle().clone();
            let state = app.state::<AppState>();
            let eng = Arc::clone(&state.engine);
            let lib = Arc::clone(&state.library);
            let prof = Arc::clone(&state.profiles);

            state.hotkeys.start_listener(move |btn_id, pressed| {
                if let Ok(playing) = trigger_button_action(&eng, &lib, &prof, &btn_id, pressed) {
                    let _ = handle.emit(
                        "sounddeck://hotkey-triggered",
                        serde_json::json!({ "button_id": btn_id, "playing": playing }),
                    );
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if let Some(st) = window.app_handle().try_state::<AppState>() {
                    if st.settings.get().minimize_to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_mixer_snapshot,
            update_mixer,
            play_button,
            release_button,
            stop_button,
            preview_sound,
            play_sound,
            stop_all,
            test_audio_output,
            list_audio_devices,
            get_audio_routing,
            set_monitor_device,
            set_live_device,
            set_latency_frames,
            get_obs_setup_steps,
            list_sounds,
            search_sounds,
            import_sound_files,
            pick_and_import_sounds,
            update_sound,
            delete_sound,
            list_categories,
            add_category,
            get_history,
            get_profiles_snapshot,
            set_active_profile,
            create_profile,
            update_grid_size,
            delete_profile,
            upsert_button,
            assign_sound_to_slot,
            remove_button,
            move_button_slot,
            export_backup,
            import_backup,
            sync_hotkeys,
            validate_hotkey,
            myinstants_search,
            myinstants_preview,
            myinstants_import,
            myinstants_open_browser,
            get_settings,
            update_settings,
            get_deck_integration_info,
            open_web_deck,
        ])
        .run(tauri::generate_context!())
        .expect("Erro ao executar o SoundDeck Studio");
}
