//! Motor de áudio em tempo real do SoundDeck Studio.
//!
//! Responsável por decodificar arquivos de áudio (MP3, WAV, OGG, FLAC, M4A, AAC)
//! via `symphonia`, aplicar corte (trim), manter cache pré-carregado em memória
//! e mixar múltiplas vozes simultaneamente com baixa latência para duas saídas
//! independentes (Monitoramento e Microfone Virtual / Live).

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use thiserror::Error;

/// Taxa de amostragem interna canônica do mixer (48 kHz estéreo, padrão OBS/Windows).
pub const INTERNAL_SAMPLE_RATE: u32 = 48_000;

#[derive(Debug, Error)]
pub enum AudioEngineError {
    #[error("Não foi possível abrir o arquivo de áudio: {0}")]
    Io(#[from] std::io::Error),
    #[error("Formato de áudio não suportado ou corrompido: {0}")]
    Decode(String),
    #[error("Nenhuma trilha de áudio encontrada no arquivo")]
    NoAudioTrack,
}

/// Papel da saída de áudio que consome o mixer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputRole {
    Monitor,
    Live,
}

/// Áudio decodificado em memória (estéreo intercalado f32 a 48 kHz).
#[derive(Debug, Clone)]
pub struct DecodedAudio {
    pub samples: Arc<Vec<f32>>,
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_ms: u64,
}

impl DecodedAudio {
    /// Total de quadros (frames) estéreo.
    pub fn total_frames(&self) -> usize {
        self.samples.len() / 2
    }
}

/// Estado do mixer exposto para a interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixerSnapshot {
    pub master_volume: f32,
    pub monitor_volume: f32,
    pub live_volume: f32,
    pub live_gain: f32,
    pub balance: f32,
    pub monitor_muted: bool,
    pub live_muted: bool,
    pub active_voices: usize,
    pub active_button_ids: Vec<String>,
    pub active_sound_ids: Vec<String>,
    pub monitor_level: f32,
    pub live_level: f32,
}

#[derive(Debug, Clone)]
struct ActiveVoice {
    voice_id: String,
    sound_id: String,
    button_id: Option<String>,
    samples: Arc<Vec<f32>>,
    start_frame: usize,
    end_frame: usize,
    monitor_pos: f64,
    live_pos: f64,
    monitor_done: bool,
    live_done: bool,
    volume: f32,
    looping: bool,
    preview_only: bool,
    stopping: bool,
    fade_gain: f32,
}

struct MixerState {
    voices: Vec<ActiveVoice>,
    master_volume: f32,
    monitor_volume: f32,
    live_volume: f32,
    live_gain: f32,
    balance: f32,
    monitor_muted: bool,
    live_muted: bool,
}

/// Núcleo thread-safe do motor de áudio.
pub struct AudioEngine {
    state: Mutex<MixerState>,
    cache: Mutex<HashMap<String, Arc<DecodedAudio>>>,
    monitor_peak: AtomicU32,
    live_peak: AtomicU32,
    monitor_active: AtomicBool,
    live_active: AtomicBool,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEngine {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(MixerState {
                voices: Vec::with_capacity(32),
                master_volume: 1.0,
                monitor_volume: 0.9,
                live_volume: 1.0,
                live_gain: 1.0,
                balance: 0.0,
                monitor_muted: false,
                live_muted: false,
            }),
            cache: Mutex::new(HashMap::new()),
            monitor_peak: AtomicU32::new(0.0f32.to_bits()),
            live_peak: AtomicU32::new(0.0f32.to_bits()),
            monitor_active: AtomicBool::new(false),
            live_active: AtomicBool::new(false),
        }
    }

    pub fn set_output_active(&self, role: OutputRole, active: bool) {
        match role {
            OutputRole::Monitor => self.monitor_active.store(active, Ordering::Relaxed),
            OutputRole::Live => self.live_active.store(active, Ordering::Relaxed),
        }
    }

    /// Decodifica um arquivo de áudio (MP3, WAV, OGG, FLAC, M4A, AAC) para 48 kHz estéreo.
    pub fn decode_file(path: &Path) -> Result<DecodedAudio, AudioEngineError> {
        let file = File::open(path)?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());

        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(&ext.to_lowercase());
        }

        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                mss,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .map_err(|e| AudioEngineError::Decode(e.to_string()))?;

        let mut format = probed.format;
        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or(AudioEngineError::NoAudioTrack)?;

        let track_id = track.id;
        let source_rate = track
            .codec_params
            .sample_rate
            .unwrap_or(INTERNAL_SAMPLE_RATE);
        let mut _channels: u16 = 2;

        let mut decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .map_err(|e| AudioEngineError::Decode(e.to_string()))?;

        let mut raw_stereo: Vec<f32> = Vec::new();
        let mut sample_buf: Option<SampleBuffer<f32>> = None;

        loop {
            let packet = match format.next_packet() {
                Ok(packet) => packet,
                Err(SymphoniaError::IoError(err))
                    if err.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    break;
                }
                Err(SymphoniaError::ResetRequired) => {
                    decoder.reset();
                    continue;
                }
                Err(_) => break,
            };

            if packet.track_id() != track_id {
                continue;
            }

            match decoder.decode(&packet) {
                Ok(audio_buf) => {
                    let spec = *audio_buf.spec();
                    _channels = spec.channels.count() as u16;
                    if sample_buf.is_none() {
                        sample_buf = Some(SampleBuffer::<f32>::new(
                            audio_buf.capacity() as u64,
                            spec,
                        ));
                    }
                    if let Some(buf) = &mut sample_buf {
                        buf.copy_interleaved_ref(audio_buf);
                        let slice = buf.samples();
                        push_as_stereo(slice, _channels as usize, &mut raw_stereo);
                    }
                }
                Err(SymphoniaError::DecodeError(_)) => continue,
                Err(_) => break,
            }
        }

        if raw_stereo.is_empty() {
            return Err(AudioEngineError::Decode(
                "Arquivo sem amostras decodificáveis".into(),
            ));
        }

        let resampled = if source_rate != INTERNAL_SAMPLE_RATE {
            resample_stereo_linear(&raw_stereo, source_rate, INTERNAL_SAMPLE_RATE)
        } else {
            raw_stereo
        };

        let frames = resampled.len() / 2;
        let duration_ms = ((frames as u64) * 1000) / INTERNAL_SAMPLE_RATE as u64;

        Ok(DecodedAudio {
            samples: Arc::new(resampled),
            sample_rate: INTERNAL_SAMPLE_RATE,
            channels: 2,
            duration_ms,
        })
    }

    /// Carrega um áudio no cache em memória (ou retorna o que já está em cache).
    pub fn load_or_get(&self, sound_id: &str, path: &Path) -> Result<Arc<DecodedAudio>, AudioEngineError> {
        {
            let cache = self.cache.lock();
            if let Some(existing) = cache.get(sound_id) {
                return Ok(Arc::clone(existing));
            }
        }
        let decoded = Arc::new(Self::decode_file(path)?);
        let mut cache = self.cache.lock();
        cache.insert(sound_id.to_string(), Arc::clone(&decoded));
        Ok(decoded)
    }

    /// Pré-carrega um áudio no cache sem iniciar reprodução.
    pub fn preload(&self, sound_id: &str, path: &Path) -> Result<u64, AudioEngineError> {
        let audio = self.load_or_get(sound_id, path)?;
        Ok(audio.duration_ms)
    }

    /// Remove um som do cache (ex.: quando excluído ou editado).
    pub fn evict_cache(&self, sound_id: &str) {
        self.cache.lock().remove(sound_id);
    }

    /// Inicia a reprodução de um som no mixer.
    #[allow(clippy::too_many_arguments)]
    pub fn play(
        &self,
        sound_id: &str,
        button_id: Option<String>,
        audio: Arc<DecodedAudio>,
        volume: f32,
        looping: bool,
        trim_start_ms: u64,
        trim_end_ms: Option<u64>,
        preview_only: bool,
        allow_overlap: bool,
    ) -> String {
        let total_frames = audio.total_frames();
        if total_frames == 0 {
            return String::new();
        }

        let start_frame = ms_to_frames(trim_start_ms, audio.sample_rate).min(total_frames.saturating_sub(1));
        let end_frame = trim_end_ms
            .map(|ms| ms_to_frames(ms, audio.sample_rate).clamp(start_frame + 1, total_frames))
            .unwrap_or(total_frames);

        let voice_id = uuid::Uuid::new_v4().to_string();
        let monitor_active = self.monitor_active.load(Ordering::Relaxed);
        let live_active = self.live_active.load(Ordering::Relaxed);

        let voice = ActiveVoice {
            voice_id: voice_id.clone(),
            sound_id: sound_id.to_string(),
            button_id: button_id.clone(),
            samples: Arc::clone(&audio.samples),
            start_frame,
            end_frame,
            monitor_pos: start_frame as f64,
            live_pos: start_frame as f64,
            monitor_done: !monitor_active && live_active,
            live_done: preview_only || (!live_active && monitor_active),
            volume: volume.clamp(0.0, 2.0),
            looping,
            preview_only,
            stopping: false,
            fade_gain: 1.0,
        };

        let mut state = self.state.lock();
        if !allow_overlap {
            for v in &mut state.voices {
                let same_button = button_id.is_some() && v.button_id == button_id;
                let same_sound = v.sound_id == sound_id && button_id.is_none();
                if same_button || same_sound {
                    v.stopping = true;
                    v.looping = false;
                }
            }
        }
        state.voices.push(voice);
        voice_id
    }

    /// Gera um tom de teste curto (acorde suave + pulso) para validar saída Live/OBS e fones.
    pub fn play_test_tone(&self, target: Option<OutputRole>) -> String {
        let sample_rate = INTERNAL_SAMPLE_RATE;
        let duration_sec = 1.2f32;
        let frames = (sample_rate as f32 * duration_sec) as usize;
        let mut samples = Vec::with_capacity(frames * 2);

        for i in 0..frames {
            let t = i as f32 / sample_rate as f32;
            let env = if t < 0.03 {
                t / 0.03
            } else {
                ((duration_sec - t) / (duration_sec - 0.03)).powf(1.6).max(0.0)
            };
            // Acorde limpo (A4 + C#5 + E5)
            let sig = ((2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.45
                + (2.0 * std::f32::consts::PI * 554.37 * t).sin() * 0.30
                + (2.0 * std::f32::consts::PI * 659.25 * t).sin() * 0.25)
                * 0.35
                * env;
            samples.push(sig);
            samples.push(sig);
        }

        let audio = Arc::new(DecodedAudio {
            samples: Arc::new(samples),
            sample_rate,
            channels: 2,
            duration_ms: (duration_sec * 1000.0) as u64,
        });

        let preview_only = matches!(target, Some(OutputRole::Monitor));
        let mut state = self.state.lock();
        let voice_id = uuid::Uuid::new_v4().to_string();
        let live_only = matches!(target, Some(OutputRole::Live));

        state.voices.push(ActiveVoice {
            voice_id: voice_id.clone(),
            sound_id: "__test_tone__".to_string(),
            button_id: None,
            samples: Arc::clone(&audio.samples),
            start_frame: 0,
            end_frame: frames,
            monitor_pos: 0.0,
            live_pos: 0.0,
            monitor_done: live_only,
            live_done: preview_only,
            volume: 0.85,
            looping: false,
            preview_only,
            stopping: false,
            fade_gain: 1.0,
        });
        voice_id
    }

    /// Para todas as vozes associadas a um botão específico.
    pub fn stop_button(&self, button_id: &str) {
        let mut state = self.state.lock();
        for v in &mut state.voices {
            if v.button_id.as_deref() == Some(button_id) {
                v.stopping = true;
                v.looping = false;
            }
        }
    }

    /// Para todas as vozes associadas a um sound_id específico.
    pub fn stop_sound(&self, sound_id: &str) {
        let mut state = self.state.lock();
        for v in &mut state.voices {
            if v.sound_id == sound_id {
                v.stopping = true;
                v.looping = false;
            }
        }
    }

    /// Para imediatamente todos os sons em reprodução (com fade-out anti-clique).
    pub fn stop_all(&self) {
        let mut state = self.state.lock();
        for v in &mut state.voices {
            v.stopping = true;
            v.looping = false;
        }
    }

    pub fn is_button_playing(&self, button_id: &str) -> bool {
        let state = self.state.lock();
        state
            .voices
            .iter()
            .any(|v| !v.stopping && v.button_id.as_deref() == Some(button_id))
    }

    /// Atualiza parâmetros do mixer em tempo real.
    pub fn update_mixer_params(
        &self,
        master_volume: Option<f32>,
        monitor_volume: Option<f32>,
        live_volume: Option<f32>,
        live_gain: Option<f32>,
        balance: Option<f32>,
        monitor_muted: Option<bool>,
        live_muted: Option<bool>,
    ) {
        let mut state = self.state.lock();
        if let Some(v) = master_volume {
            state.master_volume = v.clamp(0.0, 2.0);
        }
        if let Some(v) = monitor_volume {
            state.monitor_volume = v.clamp(0.0, 1.5);
        }
        if let Some(v) = live_volume {
            state.live_volume = v.clamp(0.0, 1.5);
        }
        if let Some(v) = live_gain {
            state.live_gain = v.clamp(0.25, 2.5);
        }
        if let Some(v) = balance {
            state.balance = v.clamp(-1.0, 1.0);
        }
        if let Some(m) = monitor_muted {
            state.monitor_muted = m;
        }
        if let Some(m) = live_muted {
            state.live_muted = m;
        }
    }

    /// Retorna um snapshot atual do mixer + níveis de pico (decaindo suavemente).
    pub fn snapshot(&self) -> MixerSnapshot {
        let state = self.state.lock();
        let active_button_ids: Vec<String> = state
            .voices
            .iter()
            .filter(|v| !v.stopping)
            .filter_map(|v| v.button_id.clone())
            .collect();
        let active_sound_ids: Vec<String> = state
            .voices
            .iter()
            .filter(|v| !v.stopping)
            .map(|v| v.sound_id.clone())
            .collect();

        let monitor_level = f32::from_bits(self.monitor_peak.load(Ordering::Relaxed));
        let live_level = f32::from_bits(self.live_peak.load(Ordering::Relaxed));

        MixerSnapshot {
            master_volume: state.master_volume,
            monitor_volume: state.monitor_volume,
            live_volume: state.live_volume,
            live_gain: state.live_gain,
            balance: state.balance,
            monitor_muted: state.monitor_muted,
            live_muted: state.live_muted,
            active_voices: state.voices.len(),
            active_button_ids,
            active_sound_ids,
            monitor_level,
            live_level,
        }
    }

    /// Preenche o buffer de saída do CPAL para o papel especificado (`Monitor` ou `Live`).
    /// Projetado para nunca bloquear por muito tempo e evitar cliques/clipping.
    pub fn render_output(
        &self,
        role: OutputRole,
        out: &mut [f32],
        device_channels: usize,
        device_sample_rate: u32,
    ) {
        out.fill(0.0);
        if device_channels == 0 || out.is_empty() {
            return;
        }

        let frames = out.len() / device_channels;
        let step = INTERNAL_SAMPLE_RATE as f64 / device_sample_rate.max(8000) as f64;

        let mut state = match self.state.try_lock() {
            Some(guard) => guard,
            None => {
                // Em caso raro de contenção momentânea, evita travar a thread de áudio.
                return;
            }
        };

        let (role_gain, is_muted) = match role {
            OutputRole::Monitor => (
                state.master_volume * state.monitor_volume,
                state.monitor_muted,
            ),
            OutputRole::Live => (
                state.master_volume * state.live_volume * state.live_gain,
                state.live_muted,
            ),
        };

        let (left_bal, right_bal) = balance_gains(state.balance);
        let monitor_active = self.monitor_active.load(Ordering::Relaxed);
        let live_active = self.live_active.load(Ordering::Relaxed);

        let mut peak: f32 = 0.0;

        for voice in &mut state.voices {
            let done_for_role = match role {
                OutputRole::Monitor => voice.monitor_done,
                OutputRole::Live => voice.live_done || voice.preview_only,
            };
            if done_for_role {
                continue;
            }

            let pos_ref = match role {
                OutputRole::Monitor => &mut voice.monitor_pos,
                OutputRole::Live => &mut voice.live_pos,
            };

            let start_f = voice.start_frame as f64;
            let end_f = voice.end_frame as f64;

            for f in 0..frames {
                if *pos_ref >= end_f {
                    if voice.looping && !voice.stopping {
                        *pos_ref = start_f + (*pos_ref - end_f);
                    } else {
                        match role {
                            OutputRole::Monitor => voice.monitor_done = true,
                            OutputRole::Live => voice.live_done = true,
                        }
                        break;
                    }
                }

                if voice.stopping {
                    voice.fade_gain = (voice.fade_gain - 0.004).max(0.0);
                    if voice.fade_gain <= 0.0001 {
                        voice.monitor_done = true;
                        voice.live_done = true;
                        break;
                    }
                }

                let idx0 = (*pos_ref as usize).min(voice.end_frame.saturating_sub(1));
                let idx1 = (idx0 + 1).min(voice.end_frame.saturating_sub(1));
                let frac = (*pos_ref - idx0 as f64) as f32;

                let l0 = voice.samples[idx0 * 2];
                let r0 = voice.samples[idx0 * 2 + 1];
                let l1 = voice.samples[idx1 * 2];
                let r1 = voice.samples[idx1 * 2 + 1];

                let sample_l = l0 + (l1 - l0) * frac;
                let sample_r = r0 + (r1 - r0) * frac;

                let gain = if is_muted {
                    0.0
                } else {
                    voice.volume * role_gain * voice.fade_gain
                };

                let out_l = sample_l * gain * left_bal;
                let out_r = sample_r * gain * right_bal;

                let base = f * device_channels;
                if device_channels == 1 {
                    let mono = (out_l + out_r) * 0.5;
                    out[base] += mono;
                } else {
                    out[base] += out_l;
                    out[base + 1] += out_r;
                    for ch in 2..device_channels {
                        out[base + ch] += (out_l + out_r) * 0.5;
                    }
                }

                *pos_ref += step;
            }
        }

        // Soft limiter anti-clipping + cálculo de pico para VU meter
        for s in out.iter_mut() {
            let clamped = soft_clip(*s);
            *s = clamped;
            let abs = clamped.abs();
            if abs > peak {
                peak = abs;
            }
        }

        // Remove vozes finalizadas em todas as saídas ativas
        state.voices.retain(|v| {
            let m_done = v.monitor_done || !monitor_active;
            let l_done = v.live_done || v.preview_only || !live_active;
            !(m_done && l_done)
        });

        let peak_atom = match role {
            OutputRole::Monitor => &self.monitor_peak,
            OutputRole::Live => &self.live_peak,
        };
        let prev = f32::from_bits(peak_atom.load(Ordering::Relaxed));
        let smoothed = if peak > prev { peak } else { prev * 0.82 };
        peak_atom.store(smoothed.to_bits(), Ordering::Relaxed);
    }
}

fn push_as_stereo(interleaved: &[f32], channels: usize, out: &mut Vec<f32>) {
    if channels == 0 {
        return;
    }
    if channels == 1 {
        out.reserve(interleaved.len() * 2);
        for &s in interleaved {
            out.push(s);
            out.push(s);
        }
    } else {
        let frames = interleaved.len() / channels;
        out.reserve(frames * 2);
        for f in 0..frames {
            let base = f * channels;
            out.push(interleaved[base]);
            out.push(interleaved[base + 1]);
        }
    }
}

fn resample_stereo_linear(input: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if src_rate == dst_rate || input.len() < 4 {
        return input.to_vec();
    }
    let src_frames = input.len() / 2;
    let ratio = src_rate as f64 / dst_rate as f64;
    let dst_frames = ((src_frames as f64) / ratio).ceil() as usize;
    let mut out = Vec::with_capacity(dst_frames * 2);

    for i in 0..dst_frames {
        let src_pos = i as f64 * ratio;
        let idx0 = (src_pos as usize).min(src_frames - 1);
        let idx1 = (idx0 + 1).min(src_frames - 1);
        let frac = (src_pos - idx0 as f64) as f32;

        let l0 = input[idx0 * 2];
        let r0 = input[idx0 * 2 + 1];
        let l1 = input[idx1 * 2];
        let r1 = input[idx1 * 2 + 1];

        out.push(l0 + (l1 - l0) * frac);
        out.push(r0 + (r1 - r0) * frac);
    }
    out
}

fn ms_to_frames(ms: u64, sample_rate: u32) -> usize {
    ((ms * sample_rate as u64) / 1000) as usize
}

fn balance_gains(balance: f32) -> (f32, f32) {
    let b = balance.clamp(-1.0, 1.0);
    if b < 0.0 {
        (1.0, 1.0 + b)
    } else {
        (1.0 - b, 1.0)
    }
}

#[inline]
fn soft_clip(x: f32) -> f32 {
    if x > 1.0 {
        1.0 - (-((x - 1.0) * 2.0)).exp() * 0.05
    } else if x < -1.0 {
        -1.0 + (-((-x - 1.0) * 2.0)).exp() * 0.05
    } else {
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mixer_play_and_stop_all() {
        let engine = AudioEngine::new();
        engine.set_output_active(OutputRole::Monitor, true);
        engine.set_output_active(OutputRole::Live, true);

        let samples = vec![0.5f32; 4800 * 2];
        let audio = Arc::new(DecodedAudio {
            samples: Arc::new(samples),
            sample_rate: INTERNAL_SAMPLE_RATE,
            channels: 2,
            duration_ms: 100,
        });

        engine.play(
            "s1",
            Some("b1".into()),
            audio,
            1.0,
            false,
            0,
            None,
            false,
            true,
        );
        assert!(engine.is_button_playing("b1"));

        let mut buf = vec![0.0f32; 512];
        engine.render_output(OutputRole::Live, &mut buf, 2, INTERNAL_SAMPLE_RATE);
        assert!(buf.iter().any(|&v| v.abs() > 0.1));

        engine.stop_all();
        assert!(!engine.is_button_playing("b1"));
    }

    #[test]
    fn test_preview_only_does_not_leak_to_live() {
        let engine = AudioEngine::new();
        engine.set_output_active(OutputRole::Monitor, true);
        engine.set_output_active(OutputRole::Live, true);

        let samples = vec![0.4f32; 2400 * 2];
        let audio = Arc::new(DecodedAudio {
            samples: Arc::new(samples),
            sample_rate: INTERNAL_SAMPLE_RATE,
            channels: 2,
            duration_ms: 50,
        });

        engine.play("s_prev", None, audio, 1.0, false, 0, None, true, true);

        let mut live_buf = vec![0.0f32; 256];
        engine.render_output(OutputRole::Live, &mut live_buf, 2, INTERNAL_SAMPLE_RATE);
        assert!(live_buf.iter().all(|&v| v == 0.0));

        let mut mon_buf = vec![0.0f32; 256];
        engine.render_output(OutputRole::Monitor, &mut mon_buf, 2, INTERNAL_SAMPLE_RATE);
        assert!(mon_buf.iter().any(|&v| v.abs() > 0.1));
    }

    #[test]
    fn test_balance_and_resampling() {
        assert_eq!(balance_gains(0.0), (1.0, 1.0));
        assert_eq!(balance_gains(-1.0), (1.0, 0.0));
        assert_eq!(balance_gains(1.0), (0.0, 1.0));

        let input = vec![0.5f32; 4410 * 2];
        let out = resample_stereo_linear(&input, 44100, 48000);
        assert!(out.len() > input.len());
    }
}
