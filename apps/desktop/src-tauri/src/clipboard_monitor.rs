//! Background clipboard monitor — polls the clipboard every ~1.5 s and
//! emits a Tauri event when new HTTP/HTTPS URLs are detected.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    time::Duration,
};

use serde::Serialize;
use tauri::{Emitter, Manager};
use tokio::time::sleep;
use tracing::debug;

use crate::commands::AppState;
use crate::events::CLIPBOARD_URLS_DETECTED;

const POLL_INTERVAL: Duration = Duration::from_millis(1500);
const MAX_CLIPBOARD_TEXT_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, Serialize)]
pub struct ClipboardUrlsEvent {
    pub urls: Vec<String>,
}

#[tauri::command]
pub async fn read_clipboard_text() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut clipboard = arboard::Clipboard::new()
            .map_err(|error| format!("Could not access the system clipboard: {error}"))?;
        let text = clipboard
            .get_text()
            .map_err(|error| format!("Could not read text from the system clipboard: {error}"))?;
        validate_clipboard_text(text)
    })
    .await
    .map_err(|error| format!("Clipboard read task failed: {error}"))?
}

fn validate_clipboard_text(text: String) -> Result<String, String> {
    if text.len() > MAX_CLIPBOARD_TEXT_BYTES {
        return Err("Clipboard text exceeds the 64 KiB limit.".to_owned());
    }

    Ok(text)
}

/// Spawns the clipboard monitor background task.
/// Only runs when clipboard_monitor_enabled is true in pp_config.
pub fn spawn_clipboard_monitor(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last_hash: u64 = 0;

        loop {
            sleep(POLL_INTERVAL).await;

            // Check if enabled.
            let state = app.state::<AppState>();
            let enabled = match state.config_service.load().await {
                Ok(cfg) => cfg.clipboard_monitor_enabled,
                Err(_) => false,
            };
            if !enabled {
                continue;
            }

            // Poll clipboard text.
            let text = match tauri::async_runtime::spawn_blocking(|| {
                let mut clip = arboard::Clipboard::new().ok()?;
                clip.get_text().ok()
            })
            .await
            {
                Ok(Some(text)) => text,
                Ok(None) => continue,
                Err(_) => continue,
            };

            // Check if content changed.
            let mut hasher = DefaultHasher::new();
            text.hash(&mut hasher);
            let hash = hasher.finish();
            if hash == last_hash {
                continue;
            }
            last_hash = hash;

            // Extract URLs.
            let urls = extract_http_urls(&text);
            if urls.is_empty() {
                continue;
            }

            debug!(count = urls.len(), "clipboard URLs detected");
            let _ = app.emit(CLIPBOARD_URLS_DETECTED, ClipboardUrlsEvent { urls });
        }
    });
}

fn extract_http_urls(text: &str) -> Vec<String> {
    text.split_whitespace()
        .filter(|word| {
            (word.starts_with("http://") || word.starts_with("https://")) && word.len() <= 8192
        })
        .map(str::to_owned)
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .take(20)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{MAX_CLIPBOARD_TEXT_BYTES, validate_clipboard_text};

    #[test]
    fn clipboard_text_within_limit_is_preserved() {
        assert_eq!(
            validate_clipboard_text("https://example.com/file.zip".to_owned()),
            Ok("https://example.com/file.zip".to_owned())
        );
    }

    #[test]
    fn oversized_clipboard_text_is_rejected() {
        let text = "x".repeat(MAX_CLIPBOARD_TEXT_BYTES + 1);
        assert_eq!(
            validate_clipboard_text(text),
            Err("Clipboard text exceeds the 64 KiB limit.".to_owned())
        );
    }
}
