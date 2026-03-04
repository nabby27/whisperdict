use crate::audio::resample_to_16k;
use crate::command_errors::CommandError;
use crate::config::{load_config, save_config, AppConfig};
use crate::global_shortcuts::{ShortcutManager, DEFAULT_SHORTCUT};
use crate::licensing;
use crate::models;
use crate::paste::paste_text;
use crate::recording::RecorderWorker;
use crate::tray::{TrayController, TrayMode};
use anyhow::{Context, Result};
use fs2::FileExt;
use serde::Serialize;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, fs, path::PathBuf, time::SystemTime};
use tauri::{AppHandle, Emitter};
use tokio::task;

pub struct AppState {
    pub config: Arc<Mutex<AppConfig>>,
    pub tray: TrayController,
    pub shortcuts: ShortcutManager,
    pub recorder: RecorderWorker,
    processing: AtomicBool,
    next_shortcut_allowed_at: Mutex<Instant>,
    _instance_lock: File,
    license_public_keys: Vec<String>,
    license_issuer: String,
    transcribe: Arc<Mutex<Option<TranscribeServer>>>,
}

#[derive(Serialize)]
pub struct ModelListResponse {
    pub models: Vec<models::ModelStatus>,
    pub active_model: String,
}

#[derive(Serialize)]
pub struct StatusResponse {
    pub recording: bool,
}

#[derive(Serialize, Clone)]
pub struct ModelProgress {
    pub model_id: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub done: bool,
    pub error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionEvent {
    pub text: String,
    pub model_id: String,
    pub duration_ms: u64,
}

impl AppState {
    pub fn new(app: &AppHandle) -> Result<Self> {
        let mut config = load_config().unwrap_or_default();
        licensing::sanitize_config(&mut config);
        let installed = models::list_models().unwrap_or_default();
        let installed_ids: Vec<String> = installed
            .into_iter()
            .filter(|m| m.installed)
            .map(|m| m.id)
            .collect();
        if !installed_ids.contains(&config.active_model) {
            if installed_ids.contains(&config.preferred_model) {
                config.active_model = config.preferred_model.clone();
            } else {
                config.active_model = "base".to_string();
            }
        }

        let shortcuts = ShortcutManager::default();
        if shortcuts.register(app, &config.shortcut).is_err() {
            config.shortcut = DEFAULT_SHORTCUT.to_string();
            shortcuts.register(app, &config.shortcut)?;
            let _ = save_config(&config);
        }

        let instance_lock = acquire_instance_lock()?;

        let state = Self {
            config: Arc::new(Mutex::new(config)),
            tray: TrayController::new(),
            shortcuts,
            recorder: RecorderWorker::new(),
            processing: AtomicBool::new(false),
            next_shortcut_allowed_at: Mutex::new(Instant::now()),
            _instance_lock: instance_lock,
            license_public_keys: licensing::trusted_public_keys(),
            license_issuer: licensing::license_issuer(),
            transcribe: Arc::new(Mutex::new(None)),
        };
        state.tray.start_animation();
        state.tray.set_mode(TrayMode::Idle);
        Ok(state)
    }

    pub async fn list_models(&self) -> Result<ModelListResponse> {
        let models = models::list_models()?;
        let config = self.config.lock().unwrap().clone();
        Ok(ModelListResponse {
            models,
            active_model: config.active_model,
        })
    }

    pub async fn download_model(&self, app: &AppHandle, model_id: &str) -> Result<()> {
        let app_handle = app.clone();
        let model_id_owned = model_id.to_string();
        let start_event = ModelProgress {
            model_id: model_id_owned.clone(),
            downloaded: 0,
            total: None,
            done: false,
            error: None,
        };
        let _ = app.emit("models:progress", start_event);
        let result = models::download_model_with_progress(model_id, move |downloaded, total| {
            let event = ModelProgress {
                model_id: model_id_owned.clone(),
                downloaded,
                total,
                done: false,
                error: None,
            };
            let _ = app_handle.emit("models:progress", event);
        })
        .await;

        match result {
            Ok(_) => {
                let event = ModelProgress {
                    model_id: model_id.to_string(),
                    downloaded: 0,
                    total: None,
                    done: true,
                    error: None,
                };
                let _ = app.emit("models:progress", event);
                Ok(())
            }
            Err(err) => {
                let event = ModelProgress {
                    model_id: model_id.to_string(),
                    downloaded: 0,
                    total: None,
                    done: true,
                    error: Some(err.to_string()),
                };
                let _ = app.emit("models:progress", event);
                Err(err)
            }
        }
    }

    pub async fn delete_model(&self, model_id: &str) -> Result<()> {
        models::delete_model(model_id)?;
        let installed = models::list_models()?;
        let installed_ids: Vec<String> = installed
            .into_iter()
            .filter(|m| m.installed)
            .map(|m| m.id)
            .collect();
        let mut config = self.config.lock().unwrap();
        if config.active_model == model_id {
            if installed_ids.contains(&config.preferred_model) {
                config.active_model = config.preferred_model.clone();
            } else if installed_ids.contains(&"base".to_string()) {
                config.active_model = "base".to_string();
            } else {
                config.active_model = "none".to_string();
            }
            save_config(&config)?;
        }
        Ok(())
    }

    pub fn set_active_model(&self, model_id: &str) -> Result<()> {
        let mut config = self.config.lock().unwrap();
        config.active_model = model_id.to_string();
        config.preferred_model = model_id.to_string();
        save_config(&config)?;
        Ok(())
    }

    pub fn get_settings(&self) -> Result<AppConfig> {
        Ok(self.config.lock().unwrap().clone())
    }

    pub fn set_language(&self, language: &str) -> Result<()> {
        let mut config = self.config.lock().unwrap();
        config.language = language.to_string();
        save_config(&config)?;
        Ok(())
    }

    pub fn import_license_file(&self, path: &str) -> Result<licensing::LicenseImportResponse> {
        let mut config = self.config.lock().unwrap();
        let import_result = licensing::import_license_file(
            path,
            &mut config,
            &self.license_public_keys,
            &self.license_issuer,
        );
        save_config(&config)?;
        match import_result {
            Ok(()) => Ok(licensing::build_import_response(&config)),
            Err(err) => Err(err),
        }
    }

    pub fn remove_license(&self) -> Result<()> {
        let mut config = self.config.lock().unwrap();
        licensing::clear_license(&mut config);
        save_config(&config)?;
        Ok(())
    }

    pub fn get_license_state(&self) -> Result<licensing::LicenseState> {
        let mut config = self.config.lock().unwrap();
        let validation = licensing::validate_current_license(
            &mut config,
            &self.license_public_keys,
            &self.license_issuer,
        )?;
        save_config(&config)?;
        Ok(licensing::build_license_state(&config, validation.message))
    }

    fn decrement_transcriptions(&self) -> Result<()> {
        let mut config = self.config.lock().unwrap();
        if config.entitlement == licensing::ENTITLEMENT_PRO
            && config.license_status == licensing::LICENSE_STATUS_VALID
        {
            return Ok(());
        }
        if config.free_transcriptions_left > 0 {
            config.free_transcriptions_left -= 1;
            save_config(&config)?;
        }
        Ok(())
    }

    fn increment_total_transcriptions(&self) -> Result<()> {
        let mut config = self.config.lock().unwrap();
        config.total_transcriptions_count = config.total_transcriptions_count.saturating_add(1);
        save_config(&config)?;
        Ok(())
    }

    pub async fn preload_transcribe_server(&self, app: &AppHandle) -> Result<()> {
        let config = self.config.lock().unwrap().clone();
        let model_id = config.active_model.clone();
        if model_id == "none" {
            return Ok(());
        }
        let model_path = models::model_path(&model_id)?;
        if !models::model_is_valid(&model_id)? {
            self.download_model(app, &model_id).await?;
        }
        let model_path_str = model_path.to_string_lossy().to_string();
        let mut guard = self.transcribe.lock().unwrap();
        let needs_restart = guard
            .as_ref()
            .map(|s| s.model_id != model_id)
            .unwrap_or(true);
        if needs_restart {
            *guard = Some(spawn_server(&model_id, &model_path_str)?);
        }
        Ok(())
    }

    pub fn set_shortcut(&self, app: &AppHandle, shortcut: &str) -> Result<()> {
        self.shortcuts.register(app, shortcut)?;
        let mut config = self.config.lock().unwrap();
        config.shortcut = shortcut.to_string();
        save_config(&config)?;
        Ok(())
    }

    pub fn status(&self) -> StatusResponse {
        let recording = self.recorder.is_recording();
        StatusResponse { recording }
    }

    pub fn claim_shortcut_trigger(&self) -> bool {
        let mut next = self.next_shortcut_allowed_at.lock().unwrap();
        let now = Instant::now();
        if now < *next {
            return false;
        }
        *next = now + Duration::from_millis(1200);
        true
    }

    pub async fn toggle_recording(&self, app: &AppHandle) -> Result<()> {
        if self.status().recording {
            self.stop_recording(app).await?;
            Ok(())
        } else {
            self.start_recording(app)?;
            Ok(())
        }
    }

    fn validate_recording_entitlement(&self, app: &AppHandle) -> Result<()> {
        let mut config = self.config.lock().unwrap();
        let validation = licensing::validate_current_license(
            &mut config,
            &self.license_public_keys,
            &self.license_issuer,
        )?;
        let free_left = config.free_transcriptions_left;
        save_config(&config)?;

        if validation.is_pro() || free_left > 0 {
            return Ok(());
        }

        self.tray.set_mode(TrayMode::Error);
        let error = CommandError::free_limit_reached();
        let _ = app.emit(
            "status:changed",
            serde_json::json!({
                "status": "error",
                "code": error.code,
                "message": error.message,
            }),
        );
        Err(error.into())
    }

    pub fn start_recording(&self, app: &AppHandle) -> Result<()> {
        if self.processing.load(Ordering::SeqCst) {
            return Ok(());
        }
        if self.recorder.is_recording() {
            return Ok(());
        }
        self.validate_recording_entitlement(app)?;
        self.recorder.start().context("start recorder")?;
        self.tray.set_mode(TrayMode::Recording);
        let _ = app.emit(
            "status:changed",
            serde_json::json!({ "status": "recording", "message": null }),
        );
        Ok(())
    }

    pub async fn stop_recording(&self, app: &AppHandle) -> Result<String> {
        if self.processing.swap(true, Ordering::SeqCst) {
            return Ok(String::new());
        }
        let _guard = ProcessingGuard {
            processing: &self.processing,
        };

        if !self.recorder.is_recording() {
            return Ok(String::new());
        }
        self.tray.set_mode(TrayMode::Processing);
        let _ = app.emit(
            "status:changed",
            serde_json::json!({ "status": "processing", "message": null }),
        );
        let audio = resample_to_16k(self.recorder.stop()?);
        if audio.samples.is_empty() {
            self.tray.set_mode(TrayMode::Idle);
            return Ok(String::new());
        }
        let trimmed_samples = trim_silence(&audio.samples);
        if !has_voice_activity(&trimmed_samples) {
            self.tray.set_mode(TrayMode::Idle);
            let _ = app.emit(
                "status:changed",
                serde_json::json!({ "status": "idle", "message": null }),
            );
            return Ok(String::new());
        }
        let config = self.config.lock().unwrap().clone();
        let model_id = config.active_model.clone();
        let model_path = models::model_path(&model_id)?;
        if !models::model_is_valid(&model_id)? {
            self.download_model(app, &model_id).await?;
        }
        let wav_path = write_temp_wav(&trimmed_samples)?;
        let model_path_str = model_path.to_string_lossy().to_string();
        let wav_path_str = wav_path.to_string_lossy().to_string();
        let server = self.transcribe.clone();
        let model_id_clone = model_id.clone();
        let start = std::time::Instant::now();
        let language = config.language.clone();
        let text_result = task::spawn_blocking(move || {
            transcribe_with_server(
                server,
                &model_id_clone,
                &model_path_str,
                &wav_path_str,
                &language,
            )
        })
        .await
        .context("transcribe task")?;
        let text = match text_result {
            Ok(text) => text,
            Err(err) => {
                self.tray.set_mode(TrayMode::Error);
                let _ = app.emit(
                    "status:changed",
                    serde_json::json!({ "status": "error", "message": err.to_string() }),
                );
                return Err(err);
            }
        };
        let _ = fs::remove_file(&wav_path);
        if !text.is_empty() {
            let _ = paste_text(app, &text);
            let _ = self.increment_total_transcriptions();
            let _ = self.decrement_transcriptions();
        }
        let _ = app.emit(
            "transcription:result",
            TranscriptionEvent {
                text: text.clone(),
                model_id: model_id.clone(),
                duration_ms: start.elapsed().as_millis() as u64,
            },
        );
        self.tray.set_mode(TrayMode::Idle);
        let _ = app.emit(
            "status:changed",
            serde_json::json!({ "status": "idle", "message": null }),
        );
        Ok(text)
    }
}

fn acquire_instance_lock() -> Result<File> {
    let config_path = crate::config::config_path()?;
    let lock_path = config_path
        .parent()
        .context("missing config directory")?
        .join("instance.lock");
    let file = File::options()
        .create(true)
        .read(true)
        .write(true)
        .open(lock_path)
        .context("open instance lock")?;
    file.try_lock_exclusive()
        .context("another Whisperdict instance is already running")?;
    Ok(file)
}

struct ProcessingGuard<'a> {
    processing: &'a AtomicBool,
}

impl Drop for ProcessingGuard<'_> {
    fn drop(&mut self) {
        self.processing.store(false, Ordering::SeqCst);
    }
}

fn write_temp_wav(samples: &[f32]) -> Result<PathBuf> {
    let mut path = env::temp_dir();
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    path.push(format!("whisperdict-{}.wav", stamp));

    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, spec).context("create wav")?;
    for &sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        let value = (clamped * i16::MAX as f32) as i16;
        writer.write_sample(value).context("write wav sample")?;
    }
    writer.finalize().context("finalize wav")?;
    Ok(path)
}

fn trim_silence(samples: &[f32]) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }

    let threshold = 0.01f32;
    let mut start = 0usize;
    while start < samples.len() && samples[start].abs() < threshold {
        start += 1;
    }

    if start >= samples.len() {
        return Vec::new();
    }

    let mut end = samples.len() - 1;
    while end > start && samples[end].abs() < threshold {
        end -= 1;
    }

    samples[start..=end].to_vec()
}

fn has_voice_activity(samples: &[f32]) -> bool {
    if samples.len() < 1600 {
        return false;
    }

    let frame = 160usize;
    let mut voiced_frames = 0usize;
    for chunk in samples.chunks(frame) {
        if chunk.is_empty() {
            continue;
        }
        let mut sum = 0.0f32;
        for sample in chunk {
            sum += sample * sample;
        }
        let rms = (sum / chunk.len() as f32).sqrt();
        if rms > 0.015 {
            voiced_frames += 1;
        }
        if voiced_frames >= 8 {
            return true;
        }
    }

    false
}

struct TranscribeServer {
    model_id: String,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

fn transcribe_with_server(
    server: Arc<Mutex<Option<TranscribeServer>>>,
    model_id: &str,
    model_path: &str,
    wav_path: &str,
    language: &str,
) -> Result<String> {
    let mut guard = server.lock().unwrap();
    let needs_restart = guard
        .as_ref()
        .map(|s| s.model_id != model_id)
        .unwrap_or(true);

    if needs_restart {
        *guard = Some(spawn_server(model_id, model_path)?);
    }

    let srv = guard.as_mut().context("missing server")?;
    writeln!(srv.stdin, "{}\t{}", language, wav_path).context("write wav path")?;
    srv.stdin.flush().context("flush stdin")?;
    let mut line = String::new();
    let read = srv.stdout.read_line(&mut line).context("read child")?;
    if read == 0 || line.trim().is_empty() {
        *guard = Some(spawn_server(model_id, model_path)?);
        let srv = guard.as_mut().context("missing server")?;
        writeln!(srv.stdin, "{}\t{}", language, wav_path).context("write wav path retry")?;
        srv.stdin.flush().context("flush stdin retry")?;
        line.clear();
        srv.stdout
            .read_line(&mut line)
            .context("read child retry")?;
    }
    Ok(line.trim().to_string())
}

fn spawn_server(model_id: &str, model_path: &str) -> Result<TranscribeServer> {
    let exe = env::current_exe().context("current exe")?;
    let mut child = Command::new(exe)
        .arg("--transcribe-server")
        .arg("--model")
        .arg(model_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .context("spawn server")?;

    let stdin = child.stdin.take().context("child stdin")?;
    let stdout = child.stdout.take().context("child stdout")?;
    Ok(TranscribeServer {
        model_id: model_id.to_string(),
        stdin,
        stdout: BufReader::new(stdout),
    })
}
