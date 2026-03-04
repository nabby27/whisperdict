use anyhow::Result;
use enigo::{
    Direction::{Click, Press, Release},
    Enigo, Key as EnigoKey, Keyboard, Settings,
};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_clipboard_manager::ClipboardExt;

pub fn paste_text(app: &AppHandle, text: &str) -> Result<()> {
    app.clipboard().write_text(text.to_string())?;
    for _ in 0..6 {
        if let Ok(current) = app.clipboard().read_text() {
            if current == text {
                break;
            }
        }
        sleep(Duration::from_millis(12));
    }

    if std::env::var("WAYLAND_DISPLAY").is_ok() {
        let _ = Command::new("wtype")
            .args([
                "-M", "ctrl", "-M", "shift", "-k", "v", "-m", "shift", "-m", "ctrl",
            ])
            .status();
        return Ok(());
    }

    if let Ok(mut enigo) = Enigo::new(&Settings::default()) {
        #[cfg(target_os = "macos")]
        let modifier = EnigoKey::Meta;
        #[cfg(not(target_os = "macos"))]
        let modifier = EnigoKey::Control;
        #[cfg(target_os = "windows")]
        let paste_key = EnigoKey::V;
        #[cfg(not(target_os = "windows"))]
        let paste_key = EnigoKey::Unicode('v');

        let _ = enigo.key(modifier, Press);
        #[cfg(target_os = "linux")]
        let _ = enigo.key(EnigoKey::Shift, Press);
        let _ = enigo.key(paste_key, Click);
        #[cfg(target_os = "linux")]
        let _ = enigo.key(EnigoKey::Shift, Release);
        let _ = enigo.key(modifier, Release);
        sleep(Duration::from_millis(20));
    }
    Ok(())
}
