//! Explorador responsável do MyInstants (https://www.myinstants.com/pt/index/br/).
//!
//! Respeita `robots.txt`, termos de uso e eventuais restrições da plataforma.
//! Nunca contorna proteções anti-bot ou CAPTCHAs; caso o acesso ou download direto
//! não seja permitido, oferece abertura no navegador e importação manual.

use reqwest::blocking::Client;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use thiserror::Error;
use url::Url;

const MYINSTANTS_BASE: &str = "https://www.myinstants.com";
const MYINSTANTS_INDEX_BR: &str = "https://www.myinstants.com/pt/index/br/";

#[derive(Debug, Error)]
pub enum MyInstantsError {
    #[error("Acesso bloqueado pelo robots.txt do MyInstants para este caminho: {0}")]
    DisallowedByRobots(String),
    #[error("A plataforma retornou restrição ou verificação (HTTP {0}). Abra o som no navegador e importe o arquivo manualmente.")]
    PlatformRestricted(u16),
    #[error("Falha de conexão com o MyInstants: {0}")]
    Network(String),
    #[error("Erro ao salvar áudio local: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MyInstantsItem {
    pub id: String,
    pub name: String,
    pub page_url: String,
    pub audio_url: Option<String>,
    pub color: String,
    pub image_url: Option<String>,
    pub duration_label: Option<String>,
    pub can_direct_import: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MyInstantsSearchResult {
    pub items: Vec<MyInstantsItem>,
    pub robots_checked: bool,
    pub direct_download_allowed: bool,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct RobotsPolicy {
    pub disallowed_paths: Vec<String>,
}

impl RobotsPolicy {
    pub fn parse(content: &str) -> Self {
        let mut disallowed = Vec::new();
        let mut in_wildcard_agent = false;

        for raw_line in content.lines() {
            let line = raw_line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let lower = line.to_lowercase();
            if let Some(agent) = lower.strip_prefix("user-agent:") {
                in_wildcard_agent = agent.trim() == "*";
            } else if in_wildcard_agent {
                if let Some(path) = line.strip_prefix("Disallow:").or_else(|| line.strip_prefix("disallow:")) {
                    let p = path.trim();
                    if !p.is_empty() {
                        disallowed.push(p.to_string());
                    }
                }
            }
        }
        Self {
            disallowed_paths: disallowed,
        }
    }

    pub fn is_allowed(&self, path: &str) -> bool {
        for rule in &self.disallowed_paths {
            if rule == "/" {
                return false;
            }
            if path.starts_with(rule) {
                return false;
            }
        }
        true
    }
}

pub struct MyInstantsExplorer {
    client: Client,
}

impl Default for MyInstantsExplorer {
    fn default() -> Self {
        Self::new()
    }
}

impl MyInstantsExplorer {
    pub fn new() -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .user_agent("SoundDeckStudio/1.0 (+desktop-soundboard; respects-robots)")
            .build()
            .unwrap_or_else(|_| Client::new());
        Self { client }
    }

    fn fetch_robots(&self) -> RobotsPolicy {
        let url = format!("{}/robots.txt", MYINSTANTS_BASE);
        match self.client.get(&url).send() {
            Ok(resp) if resp.status().is_success() => {
                let text = resp.text().unwrap_or_default();
                RobotsPolicy::parse(&text)
            }
            _ => RobotsPolicy::default(),
        }
    }

    /// Pesquisa sons no catálogo público do MyInstants respeitando `robots.txt`.
    pub fn search(&self, query: &str) -> Result<MyInstantsSearchResult, MyInstantsError> {
        let robots = self.fetch_robots();
        let trimmed = query.trim();

        let target_path = if trimmed.is_empty() {
            "/pt/index/br/".to_string()
        } else {
            let encoded: String = url::form_urlencoded::byte_serialize(trimmed.as_bytes()).collect();
            format!("/pt/search/?name={}", encoded)
        };

        if !robots.is_allowed(&target_path) {
            return Err(MyInstantsError::DisallowedByRobots(target_path));
        }

        let full_url = format!("{}{}", MYINSTANTS_BASE, target_path);
        let resp = self
            .client
            .get(&full_url)
            .send()
            .map_err(|e| MyInstantsError::Network(e.to_string()))?;

        let status = resp.status().as_u16();
        if status == 403 || status == 429 || status == 503 {
            return Err(MyInstantsError::PlatformRestricted(status));
        }
        if !resp.status().is_success() {
            return Err(MyInstantsError::Network(format!("HTTP {}", status)));
        }

        let html = resp
            .text()
            .map_err(|e| MyInstantsError::Network(e.to_string()))?;

        // Verifica se há página de verificação anti-bot
        let lower_html = html.to_lowercase();
        if lower_html.contains("cf-turnstile")
            || lower_html.contains("verify you are human")
            || lower_html.contains("captcha")
        {
            return Err(MyInstantsError::PlatformRestricted(403));
        }

        let direct_download_allowed = robots.is_allowed("/media/sounds/");
        let items = parse_instants_html(&html, direct_download_allowed);

        let notice = if !direct_download_allowed {
            Some("O robots.txt restringe download direto de mídia; use 'Abrir no navegador' e importe o arquivo manualmente.".into())
        } else if items.is_empty() {
            Some("Nenhum som encontrado para esta pesquisa.".into())
        } else {
            None
        };

        Ok(MyInstantsSearchResult {
            items,
            robots_checked: true,
            direct_download_allowed,
            notice,
        })
    }

    /// Baixa um som para um arquivo temporário caso o `robots.txt` e a plataforma autorizem.
    pub fn download_to_temp(&self, audio_url: &str, temp_dir: &Path) -> Result<PathBuf, MyInstantsError> {
        let parsed = Url::parse(audio_url)
            .map_err(|e| MyInstantsError::Network(format!("URL inválida: {}", e)))?;

        if parsed.host_str() != Some("www.myinstants.com") && parsed.host_str() != Some("myinstants.com") {
            return Err(MyInstantsError::Network(
                "Domínio de áudio fora do myinstants.com".into(),
            ));
        }

        let robots = self.fetch_robots();
        if !robots.is_allowed(parsed.path()) {
            return Err(MyInstantsError::DisallowedByRobots(parsed.path().to_string()));
        }

        let resp = self
            .client
            .get(audio_url)
            .send()
            .map_err(|e| MyInstantsError::Network(e.to_string()))?;

        let status = resp.status().as_u16();
        if status == 403 || status == 429 || status == 503 {
            return Err(MyInstantsError::PlatformRestricted(status));
        }
        if !resp.status().is_success() {
            return Err(MyInstantsError::Network(format!("HTTP {}", status)));
        }

        let bytes = resp
            .bytes()
            .map_err(|e| MyInstantsError::Network(e.to_string()))?;

        std::fs::create_dir_all(temp_dir)?;
        let ext = Path::new(parsed.path())
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mp3");
        let dest = temp_dir.join(format!("myinstants_{}.{}", uuid::Uuid::new_v4(), ext));
        std::fs::write(&dest, &bytes)?;
        Ok(dest)
    }

    pub fn open_in_browser(url: Option<&str>) -> Result<(), MyInstantsError> {
        let target = url.unwrap_or(MYINSTANTS_INDEX_BR);
        open::that(target).map_err(|e| MyInstantsError::Network(e.to_string()))
    }
}

/// Extrai os botões do HTML público do MyInstants.
pub fn parse_instants_html(html: &str, can_direct_import: bool) -> Vec<MyInstantsItem> {
    let document = Html::parse_document(html);
    let instant_sel = Selector::parse("div.instant").unwrap();
    let link_sel = Selector::parse("a.instant-link").unwrap();
    let btn_sel = Selector::parse("button.small-button").unwrap();

    let mut items = Vec::new();

    for card in document.select(&instant_sel) {
        let link = card.select(&link_sel).next();
        let name = link
            .as_ref()
            .map(|el| el.text().collect::<Vec<_>>().join(" ").trim().to_string())
            .unwrap_or_default();

        if name.is_empty() {
            continue;
        }

        let href = link
            .as_ref()
            .and_then(|el| el.value().attr("href"))
            .unwrap_or("/pt/index/br/");
        let page_url = if href.starts_with("http") {
            href.to_string()
        } else {
            format!("{}{}", MYINSTANTS_BASE, href)
        };

        let btn = card.select(&btn_sel).next();
        let onclick = btn
            .as_ref()
            .and_then(|el| el.value().attr("onclick"))
            .unwrap_or("");
        let audio_url = extract_play_url_from_onclick(onclick);

        let style = btn
            .as_ref()
            .and_then(|el| el.value().attr("style"))
            .unwrap_or("");
        let color = extract_color_from_style(style).unwrap_or_else(|| "#a855f7".to_string());

        items.push(MyInstantsItem {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            page_url,
            audio_url: audio_url.clone(),
            color,
            image_url: None,
            duration_label: None,
            can_direct_import: can_direct_import && audio_url.is_some(),
        });
    }

    items
}

fn extract_play_url_from_onclick(onclick: &str) -> Option<String> {
    // Formato típico: play('/media/sounds/arquivo.mp3', 'loader-id', 'slug')
    let start = onclick.find("play(")?;
    let rest = &onclick[start + 5..];
    let quote = rest.chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let after_quote = &rest[1..];
    let end = after_quote.find(quote)?;
    let rel = &after_quote[..end];
    if rel.starts_with("http") {
        Some(rel.to_string())
    } else if rel.starts_with('/') {
        Some(format!("{}{}", MYINSTANTS_BASE, rel))
    } else {
        None
    }
}

fn extract_color_from_style(style: &str) -> Option<String> {
    let lower = style.to_lowercase();
    let idx = lower.find("background-color:")?;
    let val = style[idx + 17..].split(';').next()?.trim();
    if val.starts_with('#') {
        Some(val.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_robots_policy_respect() {
        let robots = RobotsPolicy::parse(
            "User-agent: *\nDisallow: /admin/\nDisallow: /private/\n",
        );
        assert!(robots.is_allowed("/pt/index/br/"));
        assert!(robots.is_allowed("/media/sounds/teste.mp3"));
        assert!(!robots.is_allowed("/admin/panel"));
    }

    #[test]
    fn test_parse_instants_html() {
        let sample = r#"
        <div class="instant">
            <button class="small-button" onclick="play('/media/sounds/vine-boom.mp3', 'loader', 'vine-boom')" style="background-color:#ff0055;"></button>
            <a class="instant-link" href="/pt/instant/vine-boom-123/">Vine Boom</a>
        </div>
        "#;
        let items = parse_instants_html(sample, true);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "Vine Boom");
        assert_eq!(
            items[0].audio_url.as_deref(),
            Some("https://www.myinstants.com/media/sounds/vine-boom.mp3")
        );
        assert_eq!(items[0].color, "#ff0055");
        assert!(items[0].can_direct_import);
    }
}
