//! Gerenciador de saídas de áudio CPAL (Monitoramento + Microfone Virtual / Live).
//!
//! Mantém duas streams independentes:
//! - SAÍDA 1 (Monitoramento): fones de ouvido / caixas do streamer.
//! - SAÍDA 2 (Live): dispositivo virtual (VB-Audio Virtual Cable, Voicemeeter, etc.).
//! Trata desconexões de dispositivos sem travar a aplicação.

use crate::audio_engine::{AudioEngine, OutputRole};
use crate::virtual_audio::{classify_output_device, VirtualDeviceClassification};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, Device, SampleFormat, Stream, StreamConfig};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AudioOutputError {
    #[error("Nenhum dispositivo de saída de áudio encontrado")]
    NoOutputDevice,
    #[error("Dispositivo não encontrado: {0}")]
    DeviceNotFound(String),
    #[error("Falha ao inicializar stream de áudio: {0}")]
    StreamInit(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub virtual_info: VirtualDeviceClassification,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputStreamStatus {
    pub role: String,
    pub device_name: Option<String>,
    pub active: bool,
    pub is_virtual: bool,
    pub sample_rate: u32,
    pub buffer_frames: u32,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioRoutingStatus {
    pub monitor: OutputStreamStatus,
    pub live: OutputStreamStatus,
}

struct ManagedStream {
    _stream: Stream,
    device_name: String,
    is_virtual: bool,
    sample_rate: u32,
    buffer_frames: u32,
    disconnected: Arc<AtomicBool>,
    last_error: Arc<Mutex<Option<String>>>,
}

// `cpal::Stream` no Windows (WASAPI) precisa ser mantido vivo na thread/estado do app.
// Usamos wrapper explícito pois cpal::Stream é !Send em algumas plataformas, mas no Windows
// ele pode ser gerenciado por um worker ou protegido por Mutex quando encapsulado.
struct SendableStream(ManagedStream);
unsafe impl Send for SendableStream {}
unsafe impl Sync for SendableStream {}

pub struct AudioOutputManager {
    engine: Arc<AudioEngine>,
    monitor_stream: Mutex<Option<SendableStream>>,
    live_stream: Mutex<Option<SendableStream>>,
    latency_frames: Mutex<u32>,
}

impl AudioOutputManager {
    pub fn new(engine: Arc<AudioEngine>) -> Self {
        Self {
            engine,
            monitor_stream: Mutex::new(None),
            live_stream: Mutex::new(None),
            latency_frames: Mutex::new(512),
        }
    }

    /// Lista todos os dispositivos de saída disponíveis no Windows, destacando os virtuais.
    pub fn list_output_devices() -> Vec<AudioDeviceInfo> {
        let host = cpal::default_host();
        let default_name = host
            .default_output_device()
            .and_then(|d| d.name().ok());

        let mut list = Vec::new();
        if let Ok(devices) = host.output_devices() {
            for dev in devices {
                let name = match dev.name() {
                    Ok(n) => n,
                    Err(_) => continue,
                };
                let cfg = dev.default_output_config().ok();
                let sample_rate = cfg.as_ref().map(|c| c.sample_rate().0).unwrap_or(48_000);
                let channels = cfg.as_ref().map(|c| c.channels()).unwrap_or(2);
                let is_default = default_name.as_deref() == Some(name.as_str());
                let virtual_info = classify_output_device(&name);

                list.push(AudioDeviceInfo {
                    id: name.clone(),
                    name,
                    is_default,
                    virtual_info,
                    sample_rate,
                    channels,
                });
            }
        }
        list
    }

    /// Retorna o primeiro dispositivo virtual detectado (ex.: VB-Audio Virtual Cable), se houver.
    pub fn find_preferred_virtual_device() -> Option<String> {
        let devices = Self::list_output_devices();
        devices
            .into_iter()
            .find(|d| d.virtual_info.is_virtual)
            .map(|d| d.name)
    }

    pub fn set_latency_frames(&self, frames: u32) {
        let clamped = frames.clamp(128, 2048);
        *self.latency_frames.lock() = clamped;
    }

    pub fn get_latency_frames(&self) -> u32 {
        *self.latency_frames.lock()
    }

    /// Configura a Saída 1 (Monitoramento). `None` usa o dispositivo padrão do Windows.
    pub fn set_monitor_device(&self, device_name: Option<String>) -> Result<OutputStreamStatus, AudioOutputError> {
        let buffer_frames = *self.latency_frames.lock();
        let host = cpal::default_host();

        let device = match device_name {
            Some(ref name) if !name.is_empty() && name != "default" => {
                find_device_by_name(&host, name)?
            }
            _ => host
                .default_output_device()
                .ok_or(AudioOutputError::NoOutputDevice)?,
        };

        let managed = self.build_stream(OutputRole::Monitor, &device, buffer_frames)?;
        self.engine.set_output_active(OutputRole::Monitor, true);
        let status = status_from_managed("monitor", &managed);
        *self.monitor_stream.lock() = Some(SendableStream(managed));
        Ok(status)
    }

    /// Configura a Saída 2 (Live / Microfone Virtual). `None` desativa a saída Live.
    pub fn set_live_device(&self, device_name: Option<String>) -> Result<OutputStreamStatus, AudioOutputError> {
        let buffer_frames = *self.latency_frames.lock();
        match device_name {
            Some(ref name) if !name.is_empty() && name != "none" => {
                let host = cpal::default_host();
                let device = find_device_by_name(&host, name)?;
                let managed = self.build_stream(OutputRole::Live, &device, buffer_frames)?;
                self.engine.set_output_active(OutputRole::Live, true);
                let status = status_from_managed("live", &managed);
                *self.live_stream.lock() = Some(SendableStream(managed));
                Ok(status)
            }
            _ => {
                *self.live_stream.lock() = None;
                self.engine.set_output_active(OutputRole::Live, false);
                Ok(OutputStreamStatus {
                    role: "live".into(),
                    device_name: None,
                    active: false,
                    is_virtual: false,
                    sample_rate: 48_000,
                    buffer_frames,
                    error: None,
                })
            }
        }
    }

    /// Reinicia as streams ativas com o novo tamanho de buffer (latência).
    pub fn apply_latency(&self, frames: u32) -> AudioRoutingStatus {
        self.set_latency_frames(frames);
        let mon_name = self
            .monitor_stream
            .lock()
            .as_ref()
            .map(|s| s.0.device_name.clone());
        let live_name = self
            .live_stream
            .lock()
            .as_ref()
            .map(|s| s.0.device_name.clone());

        if let Some(name) = mon_name {
            let _ = self.set_monitor_device(Some(name));
        }
        if let Some(name) = live_name {
            let _ = self.set_live_device(Some(name));
        }
        self.status()
    }

    pub fn status(&self) -> AudioRoutingStatus {
        let buffer_frames = *self.latency_frames.lock();
        let monitor = match &*self.monitor_stream.lock() {
            Some(s) => status_from_managed("monitor", &s.0),
            None => OutputStreamStatus {
                role: "monitor".into(),
                device_name: None,
                active: false,
                is_virtual: false,
                sample_rate: 48_000,
                buffer_frames,
                error: None,
            },
        };
        let live = match &*self.live_stream.lock() {
            Some(s) => status_from_managed("live", &s.0),
            None => OutputStreamStatus {
                role: "live".into(),
                device_name: None,
                active: false,
                is_virtual: false,
                sample_rate: 48_000,
                buffer_frames,
                error: None,
            },
        };

        AudioRoutingStatus { monitor, live }
    }

    fn build_stream(
        &self,
        role: OutputRole,
        device: &Device,
        buffer_frames: u32,
    ) -> Result<ManagedStream, AudioOutputError> {
        let device_name = device.name().unwrap_or_else(|_| "Dispositivo Desconhecido".into());
        let default_cfg = device
            .default_output_config()
            .map_err(|e| AudioOutputError::StreamInit(e.to_string()))?;

        let sample_format = default_cfg.sample_format();
        let sample_rate = default_cfg.sample_rate().0;
        let channels = default_cfg.channels();

        let config = StreamConfig {
            channels,
            sample_rate: default_cfg.sample_rate(),
            buffer_size: BufferSize::Fixed(buffer_frames),
        };

        let engine = Arc::clone(&self.engine);
        let disconnected = Arc::new(AtomicBool::new(false));
        let last_error = Arc::new(Mutex::new(None));

        let disc_err = Arc::clone(&disconnected);
        let msg_err = Arc::clone(&last_error);
        let engine_err = Arc::clone(&engine);

        let err_fn = move |err: cpal::StreamError| {
            disc_err.store(true, Ordering::Relaxed);
            *msg_err.lock() = Some(format!("Dispositivo desconectado ou erro de áudio: {}", err));
            engine_err.set_output_active(role, false);
        };

        let stream = match sample_format {
            SampleFormat::F32 => device.build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    engine.render_output(role, data, channels as usize, sample_rate);
                },
                err_fn,
                None,
            ),
            SampleFormat::I16 => {
                let mut scratch = Vec::<f32>::new();
                device.build_output_stream(
                    &config,
                    move |data: &mut [i16], _| {
                        if scratch.len() != data.len() {
                            scratch.resize(data.len(), 0.0);
                        }
                        engine.render_output(role, &mut scratch, channels as usize, sample_rate);
                        for (dst, &src) in data.iter_mut().zip(scratch.iter()) {
                            *dst = (src.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                        }
                    },
                    err_fn,
                    None,
                )
            }
            SampleFormat::U16 => {
                let mut scratch = Vec::<f32>::new();
                device.build_output_stream(
                    &config,
                    move |data: &mut [u16], _| {
                        if scratch.len() != data.len() {
                            scratch.resize(data.len(), 0.0);
                        }
                        engine.render_output(role, &mut scratch, channels as usize, sample_rate);
                        for (dst, &src) in data.iter_mut().zip(scratch.iter()) {
                            let norm = (src.clamp(-1.0, 1.0) + 1.0) * 0.5;
                            *dst = (norm * u16::MAX as f32) as u16;
                        }
                    },
                    err_fn,
                    None,
                )
            }
            other => {
                return Err(AudioOutputError::StreamInit(format!(
                    "Formato de amostra não suportado: {:?}",
                    other
                )));
            }
        }
        .map_err(|e| {
            // Fallback para BufferSize::Default caso o driver não aceite Fixed
            AudioOutputError::StreamInit(e.to_string())
        });

        let stream = match stream {
            Ok(s) => s,
            Err(_) => {
                let fallback_cfg = StreamConfig {
                    channels,
                    sample_rate: default_cfg.sample_rate(),
                    buffer_size: BufferSize::Default,
                };
                let engine2 = Arc::clone(&self.engine);
                let disc_err2 = Arc::clone(&disconnected);
                let msg_err2 = Arc::clone(&last_error);
                let engine_err2 = Arc::clone(&engine2);
                let err_fn2 = move |err: cpal::StreamError| {
                    disc_err2.store(true, Ordering::Relaxed);
                    *msg_err2.lock() = Some(format!("Erro de stream: {}", err));
                    engine_err2.set_output_active(role, false);
                };
                device
                    .build_output_stream(
                        &fallback_cfg,
                        move |data: &mut [f32], _| {
                            engine2.render_output(role, data, channels as usize, sample_rate);
                        },
                        err_fn2,
                        None,
                    )
                    .map_err(|e| AudioOutputError::StreamInit(e.to_string()))?
            }
        };

        stream
            .play()
            .map_err(|e| AudioOutputError::StreamInit(e.to_string()))?;

        let is_virtual = classify_output_device(&device_name).is_virtual;

        Ok(ManagedStream {
            _stream: stream,
            device_name,
            is_virtual,
            sample_rate,
            buffer_frames,
            disconnected,
            last_error,
        })
    }
}

fn find_device_by_name(host: &cpal::Host, name: &str) -> Result<Device, AudioOutputError> {
    let devices = host
        .output_devices()
        .map_err(|e| AudioOutputError::StreamInit(e.to_string()))?;
    for dev in devices {
        if let Ok(n) = dev.name() {
            if n == name {
                return Ok(dev);
            }
        }
    }
    Err(AudioOutputError::DeviceNotFound(name.to_string()))
}

fn status_from_managed(role: &str, m: &ManagedStream) -> OutputStreamStatus {
    let disconnected = m.disconnected.load(Ordering::Relaxed);
    let err = m.last_error.lock().clone();
    OutputStreamStatus {
        role: role.to_string(),
        device_name: Some(m.device_name.clone()),
        active: !disconnected,
        is_virtual: m.is_virtual,
        sample_rate: m.sample_rate,
        buffer_frames: m.buffer_frames,
        error: err,
    }
}
