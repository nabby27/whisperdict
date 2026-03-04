use anyhow::{Context, Result};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

pub const DEFAULT_SHORTCUT: &str = "Ctrl+Alt+Space";

#[derive(Clone, Default)]
pub struct ShortcutManager {
    current: Arc<Mutex<Option<Shortcut>>>,
}

impl ShortcutManager {
    pub fn register(&self, app: &AppHandle, shortcut: &str) -> Result<()> {
        let parsed = parse_shortcut(shortcut)?;
        let mut current = self.current.lock().unwrap();

        if current.as_ref() == Some(&parsed) {
            return Ok(());
        }

        app.global_shortcut()
            .register(parsed)
            .with_context(|| format!("register shortcut {shortcut}"))?;

        if let Some(previous) = current.take() {
            let _ = app.global_shortcut().unregister(previous);
        }

        *current = Some(parsed);
        Ok(())
    }
}

fn parse_shortcut(input: &str) -> Result<Shortcut> {
    let normalized = normalize_shortcut(input);
    Shortcut::from_str(&normalized).with_context(|| format!("invalid shortcut: {input}"))
}

fn normalize_shortcut(input: &str) -> String {
    let mut normalized = Vec::new();

    for token in input.split('+') {
        let part = token.trim();
        if part.is_empty() {
            continue;
        }

        let mapped = match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "Control".to_string(),
            "alt" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "cmd" | "command" | "meta" | "win" | "super" => "Super".to_string(),
            "space" => "Space".to_string(),
            _ if part.len() == 1 => part.to_ascii_uppercase(),
            _ => part.to_string(),
        };

        normalized.push(mapped);
    }

    normalized.join("+")
}
