# SoundDeck Studio

Soundboard desktop profissional para streamers inspirado no Elgato Stream Deck, desenvolvido em **Rust + Tauri + HTML5/CSS3/JS** com motor de áudio de baixa latência (`cpal` + `symphonia`).

## Recursos Principais

- **Duas Saídas de Áudio Independentes:**
  - **Saída 1 (Monitoramento):** Fones de ouvido do streamer (incluindo pré-visualização isolada).
  - **Saída 2 (Live / Microfone Virtual):** Envia efeitos diretamente para `VB-Audio Virtual Cable`, `Voicemeeter` ou outro cabo virtual sem interferir no microfone físico.
- **Compatibilidade Universal com Stream Decks:**
  - Servidor HTTP local (`http://127.0.0.1:18420`) com endpoints `/api/trigger/slot/{n}`, `/api/trigger/button/{id}`, `/api/stop-all` e `/api/profile/{id}`.
  - **Web Deck Sem Fio** (`/deck`) para celular e tablet na rede Wi-Fi.
  - Atalhos globais de teclado (`F1`–`F24`, `Ctrl+Shift+...`) mesmo com o app minimizado.
- **Biblioteca & Editor:** Suporte a `MP3`, `WAV`, `OGG`, `FLAC`, `M4A` e `AAC`, corte (`trim`), categorias, favoritos, pesquisa instantânea e histórico.
- **MyInstants Explorer:** Descoberta responsável respeitando `robots.txt` e importação local para uso offline.
- **Perfis e Backup:** Perfis pré-configurados (*TikTok Live*, *Twitch*, *YouTube*, *Memes*, *Jogos*, *Personalizado*), grades `4x4`, `5x4`, `5x5`, `6x4`, `6x6` e exportação/importação JSON.

## Como Compilar e Rodar (Windows)

```powershell
cd src-tauri
cargo test
cargo build --release
```
