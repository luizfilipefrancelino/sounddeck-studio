//! Servidor local de integração universal para Stream Decks e Web Deck.
//!
//! Expõe uma API HTTP leve (porta padrão 18420) e um Web Deck responsivo (`/deck`)
//! compatível com Elgato Stream Deck (Mini, MK.2, XL, +, Neo, Pedal),
//! Loupedeck, Razer Stream Controller, Fifine, Ulanzi, Ajazz, Touch Portal,
//! Bitfocus Companion e navegadores móveis na rede local.

use crate::audio_engine::AudioEngine;
use crate::profiles::{ProfileManager, TriggerMode};
use crate::sound_library::SoundLibrary;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const DEFAULT_DECK_PORT: u16 = 18420;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedDeckController {
    pub name: String,
    pub vendor: String,
    pub pnp_id: String,
    pub integration_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeckServerInfo {
    pub running: bool,
    pub port: u16,
    pub local_api_url: String,
    pub web_deck_url: String,
    pub lan_web_deck_url: Option<String>,
}

pub struct DeckServer {
    running: Arc<AtomicBool>,
    port: u16,
}

impl DeckServer {
    pub fn start(
        port: u16,
        engine: Arc<AudioEngine>,
        library: Arc<SoundLibrary>,
        profiles: Arc<ProfileManager>,
    ) -> Self {
        let running = Arc::new(AtomicBool::new(false));
        let running_flag = Arc::clone(&running);

        std::thread::spawn(move || {
            let bind_addr = format!("0.0.0.0:{}", port);
            let Ok(listener) = TcpListener::bind(&bind_addr) else {
                return;
            };
            running_flag.store(true, Ordering::Relaxed);

            for stream in listener.incoming() {
                if !running_flag.load(Ordering::Relaxed) {
                    break;
                }
                if let Ok(stream) = stream {
                    let eng = Arc::clone(&engine);
                    let lib = Arc::clone(&library);
                    let prof = Arc::clone(&profiles);
                    std::thread::spawn(move || {
                        handle_client(stream, &eng, &lib, &prof);
                    });
                }
            }
        });

        Self { running, port }
    }

    pub fn info(&self) -> DeckServerInfo {
        let lan_ip = detect_lan_ip();
        DeckServerInfo {
            running: self.running.load(Ordering::Relaxed),
            port: self.port,
            local_api_url: format!("http://127.0.0.1:{}", self.port),
            web_deck_url: format!("http://127.0.0.1:{}/deck", self.port),
            lan_web_deck_url: lan_ip.map(|ip| format!("http://{}:{}/deck", ip, self.port)),
        }
    }
}

fn handle_client(
    mut stream: TcpStream,
    engine: &AudioEngine,
    library: &SoundLibrary,
    profiles: &ProfileManager,
) {
    let mut buf = [0u8; 4096];
    let Ok(n) = stream.read(&mut buf) else {
        return;
    };
    if n == 0 {
        return;
    }

    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let _method = parts.next().unwrap_or("GET");
    let raw_path = parts.next().unwrap_or("/");
    let path = raw_path.split('?').next().unwrap_or("/");

    if path == "/deck" || path == "/" {
        let html = build_web_deck_html();
        send_response(&mut stream, 200, "text/html; charset=utf-8", html.as_bytes());
        return;
    }

    if path == "/api/status" {
        let profile = profiles.get_active_profile();
        let mixer = engine.snapshot();
        let payload = serde_json::json!({
            "ok": true,
            "active_profile": profile,
            "mixer": mixer,
        });
        send_json(&mut stream, 200, &payload);
        return;
    }

    if path == "/api/profiles" {
        let snap = profiles.snapshot();
        send_json(&mut stream, 200, &snap);
        return;
    }

    if path == "/api/stop-all" {
        engine.stop_all();
        send_json(&mut stream, 200, &serde_json::json!({ "ok": true, "stopped": true }));
        return;
    }

    if let Some(slot_str) = path.strip_prefix("/api/trigger/slot/") {
        if let Ok(slot_num) = slot_str.parse::<usize>() {
            let profile = profiles.get_active_profile();
            // Aceita índice 0-based ou 1-based? Usamos 0-based na API interna (/slot/0, /slot/1...)
            if let Some(btn) = profile.buttons.iter().find(|b| b.slot_index == slot_num).cloned() {
                let res = fire_button(engine, library, &btn);
                send_json(&mut stream, 200, &serde_json::json!({ "ok": res.is_ok(), "button": btn.label, "error": res.err() }));
            } else {
                send_json(&mut stream, 404, &serde_json::json!({ "ok": false, "error": "Slot vazio" }));
            }
            return;
        }
    }

    if let Some(btn_id) = path.strip_prefix("/api/trigger/button/") {
        let profile = profiles.get_active_profile();
        if let Some(btn) = profile.buttons.iter().find(|b| b.id == btn_id).cloned() {
            let res = fire_button(engine, library, &btn);
            send_json(&mut stream, 200, &serde_json::json!({ "ok": res.is_ok(), "button": btn.label, "error": res.err() }));
        } else {
            send_json(&mut stream, 404, &serde_json::json!({ "ok": false, "error": "Botão não encontrado" }));
        }
        return;
    }

    if let Some(prof_id) = path.strip_prefix("/api/profile/") {
        match profiles.set_active_profile(prof_id) {
            Ok(p) => send_json(&mut stream, 200, &serde_json::json!({ "ok": true, "profile": p.name })),
            Err(e) => send_json(&mut stream, 404, &serde_json::json!({ "ok": false, "error": e.to_string() })),
        }
        return;
    }

    send_json(&mut stream, 404, &serde_json::json!({ "ok": false, "error": "Endpoint não encontrado" }));
}

fn fire_button(
    engine: &AudioEngine,
    library: &SoundLibrary,
    btn: &crate::profiles::SoundButton,
) -> Result<bool, String> {
    if btn.trigger_mode == TriggerMode::Toggle && engine.is_button_playing(&btn.id) {
        engine.stop_button(&btn.id);
        return Ok(false);
    }
    let Some(sound) = library.get_sound(&btn.sound_id) else {
        return Err("Áudio não encontrado".into());
    };
    let decoded = engine
        .load_or_get(&sound.id, Path::new(&sound.file_path))
        .map_err(|e| e.to_string())?;
    let vol = (sound.volume * btn.volume).clamp(0.0, 2.0);
    engine.play(
        &sound.id,
        Some(btn.id.clone()),
        decoded,
        vol,
        btn.looping,
        sound.trim_start_ms,
        sound.trim_end_ms,
        false,
        btn.allow_overlap,
    );
    library.record_play(&sound.id, Some(btn.id.clone()));
    Ok(true)
}

fn send_json<T: Serialize>(stream: &mut TcpStream, status: u16, value: &T) {
    let body = serde_json::to_string(value).unwrap_or_else(|_| "{}".into());
    send_response(stream, status, "application/json; charset=utf-8", body.as_bytes());
}

fn send_response(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) {
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        _ => "Error",
    };
    let header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        status,
        reason,
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn detect_lan_ip() -> Option<String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let addr = socket.local_addr().ok()?;
    Some(addr.ip().to_string())
}

/// Detecta hardware Stream Deck / controladores compatíveis conectados via USB no Windows.
#[cfg(target_os = "windows")]
pub fn detect_connected_decks() -> Vec<DetectedDeckController> {
    use std::process::Command;
    // Consulta dispositivos HID/USB conhecidos (Elgato VID_0FD9, Loupedeck VID_2EC2, Razer VID_1532, etc.)
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "Get-PnpDevice -PresentOnly -ErrorAction SilentlyContinue | Where-Object { $_.InstanceId -match 'VID_0FD9|VID_2EC2|VID_1532|VID_3554|VID_0483' } | Select-Object FriendlyName,InstanceId | ConvertTo-Json -Compress",
        ])
        .output();

    let Ok(out) = output else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() {
        return Vec::new();
    }

    let mut list = Vec::new();
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
    let entries = match parsed {
        serde_json::Value::Array(arr) => arr,
        obj @ serde_json::Value::Object(_) => vec![obj],
        _ => Vec::new(),
    };

    for item in entries {
        let name = item["FriendlyName"]
            .as_str()
            .unwrap_or("Controlador USB")
            .to_string();
        let pnp = item["InstanceId"].as_str().unwrap_or("").to_string();
        let upper = pnp.to_uppercase();
        let vendor = if upper.contains("VID_0FD9") {
            "Elgato Stream Deck"
        } else if upper.contains("VID_2EC2") {
            "Loupedeck"
        } else if upper.contains("VID_1532") {
            "Razer Stream Controller"
        } else {
            "Controlador Macro / Deck"
        };
        list.push(DetectedDeckController {
            name,
            vendor: vendor.to_string(),
            pnp_id: pnp,
            integration_mode: "API HTTP Local + Hotkeys F13-F24".to_string(),
        });
    }
    list
}

#[cfg(not(target_os = "windows"))]
pub fn detect_connected_decks() -> Vec<DetectedDeckController> {
    Vec::new()
}

fn build_web_deck_html() -> &'static str {
    r#"<!DOCTYPE html>
<html lang="pt-BR">
<head>
<meta charset="UTF-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no"/>
<title>SoundDeck Studio — Web Deck</title>
<style>
  *{box-sizing:border-box;margin:0;padding:0}
  body{background:#07090e;color:#f1f5f9;font-family:system-ui,-apple-system,sans-serif;padding:14px;min-height:100vh;display:flex;flex-direction:column;gap:12px}
  header{display:flex;justify-content:space-between;align-items:center;gap:10px}
  h1{font-size:16px;font-weight:700}
  .stop{background:#dc2626;color:#fff;border:none;border-radius:10px;padding:10px 16px;font-weight:700;cursor:pointer}
  .grid{display:grid;gap:10px;flex:1}
  .pad{border-radius:16px;background:linear-gradient(165deg,#171d2b,#0e121c);border:1px solid rgba(255,255,255,.1);color:#fff;display:flex;flex-direction:column;align-items:center;justify-content:center;padding:12px;min-height:86px;font-weight:600;font-size:13px;cursor:pointer;position:relative}
  .pad.playing{border-color:#00d2ff;box-shadow:0 0 22px rgba(0,210,255,.55)}
  .pad.empty{opacity:.25;border-style:dashed}
</style>
</head>
<body>
  <header>
    <h1 id="title">SoundDeck Web</h1>
    <button class="stop" onclick="fetch('/api/stop-all',{method:'POST'})">PARAR TODOS</button>
  </header>
  <div class="grid" id="grid"></div>
<script>
async function refresh(){
  const r=await fetch('/api/status');const d=await r.json();
  const p=d.active_profile;const active=new Set(d.mixer.active_button_ids||[]);
  document.getElementById('title').textContent='SoundDeck — '+p.name;
  const g=document.getElementById('grid');
  g.style.gridTemplateColumns=`repeat(${p.grid_cols},minmax(0,1fr))`;
  g.innerHTML='';
  for(let i=0;i<p.grid_cols*p.grid_rows;i++){
    const b=p.buttons.find(x=>x.slot_index===i);
    const el=document.createElement('button');
    if(!b){el.className='pad empty';el.textContent='+';}
    else{
      el.className='pad'+(active.has(b.id)?' playing':'');
      el.style.borderColor=active.has(b.id)?b.color:'rgba(255,255,255,.1)';
      el.textContent=b.label;
      el.onclick=()=>fetch('/api/trigger/button/'+b.id,{method:'POST'}).then(refresh);
    }
    g.appendChild(el);
  }
}
refresh();setInterval(refresh,350);
</script>
</body>
</html>"#
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_web_deck_html_contains_api_hooks() {
        let html = build_web_deck_html();
        assert!(html.contains("/api/status"));
        assert!(html.contains("/api/stop-all"));
        assert!(html.contains("/api/trigger/button/"));
    }
}
