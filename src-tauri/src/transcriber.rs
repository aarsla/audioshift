use anyhow::{Context, Result};
use parakeet_rs::{ParakeetTDT, TimestampMode, Transcriber};
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Emitter;
use whisper_rs::{WhisperContext, WhisperContextParameters, FullParams, SamplingStrategy};

use crate::fastconformer::FastConformer;
use crate::model_registry::{self, Engine, ModelFile};

/// (model_id, model), so we know which Parakeet model is loaded.
static PARAKEET_MODEL: Mutex<Option<(String, ParakeetTDT)>> = Mutex::new(None);
/// (model_id, WhisperContext) — we store the id to know which model is loaded.
static WHISPER_CTX: Mutex<Option<(String, WhisperContext)>> = Mutex::new(None);
static FASTCONFORMER: Mutex<Option<FastConformer>> = Mutex::new(None);
static DOWNLOAD_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

pub fn is_downloading() -> bool {
    DOWNLOAD_IN_PROGRESS.load(Ordering::Relaxed)
}

// --- Download / delete ---

async fn download_file(
    url: &str,
    dest: &Path,
    app: &tauri::AppHandle,
    label: &str,
    model_id: &str,
    overall_total: u64,
    cumulative_offset: u64,
) -> Result<u64> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;

    let client = reqwest::Client::new();
    let resp = client.get(url).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);

    let mut stream = resp.bytes_stream();
    let mut file = tokio::fs::File::create(dest).await?;
    let mut downloaded: u64 = 0;
    let mut last_overall_pct: u32 =
        ((cumulative_offset as f64 / overall_total as f64) * 100.0).min(99.0) as u32;

    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;

        let progress = if total > 0 {
            (downloaded as f64 / total as f64 * 100.0) as u32
        } else {
            0
        };
        let overall_downloaded = cumulative_offset + downloaded;
        let overall_progress =
            ((overall_downloaded as f64 / overall_total as f64) * 100.0).min(99.0) as u32;

        if overall_progress != last_overall_pct {
            last_overall_pct = overall_progress;
            let _ = app.emit(
                "model-download-progress",
                serde_json::json!({
                    "file": label,
                    "modelId": model_id,
                    "progress": progress,
                    "downloaded": downloaded,
                    "total": total,
                    "overall_downloaded": overall_downloaded,
                    "overall_total": overall_total,
                    "overall_progress": overall_progress,
                }),
            );
        }
    }

    file.flush().await?;
    Ok(downloaded)
}

/// Temporary name for a file being downloaded, next to its final path.
fn partial_path(dir: &Path, file: &ModelFile) -> PathBuf {
    dir.join(format!("{}.download", model_registry::file_dest_name(file)))
}

/// Downloads missing and outdated files. Installed files are only replaced once
/// every download has succeeded, so a failed update leaves the old model working.
async fn download_files(app: &tauri::AppHandle, model_id: &str) -> Result<()> {
    let def = model_registry::find_model(model_id)
        .with_context(|| format!("Unknown model: {}", model_id))?;

    let dir = model_registry::model_dir(model_id);
    tokio::fs::create_dir_all(&dir).await?;

    let files = model_registry::files_to_download(def, &dir);
    let overall_total: u64 = files.iter().map(|f| f.bytes).sum();

    let _ = app.emit(
        "model-download-progress",
        serde_json::json!({
            "file": "starting",
            "modelId": model_id,
            "progress": 0,
            "overall_downloaded": 0,
            "overall_total": overall_total,
            "overall_progress": 0,
        }),
    );

    let result = fetch_and_install(app, model_id, &dir, &files, overall_total).await;
    if result.is_err() {
        for file in &files {
            let _ = tokio::fs::remove_file(partial_path(&dir, file)).await;
        }
    }
    result?;

    let _ = app.emit(
        "model-download-progress",
        serde_json::json!({
            "file": "complete",
            "modelId": model_id,
            "progress": 100,
            "overall_downloaded": overall_total,
            "overall_total": overall_total,
            "overall_progress": 100,
        }),
    );

    Ok(())
}

async fn fetch_and_install(
    app: &tauri::AppHandle,
    model_id: &str,
    dir: &Path,
    files: &[&ModelFile],
    overall_total: u64,
) -> Result<()> {
    let mut cumulative_offset: u64 = 0;
    for file in files {
        let label = file.url.rsplit('/').next().unwrap_or("file");
        let downloaded = download_file(
            file.url,
            &partial_path(dir, file),
            app,
            label,
            model_id,
            overall_total,
            cumulative_offset,
        )
        .await
        .with_context(|| format!("Failed to download {}", label))?;
        anyhow::ensure!(
            downloaded == file.bytes,
            "Download of {} is incomplete: got {} of {} bytes",
            label,
            downloaded,
            file.bytes
        );
        cumulative_offset += downloaded;
    }

    // Windows cannot replace files that a loaded model still holds open.
    unload_model(model_id);
    for file in files {
        let dest = dir.join(model_registry::file_dest_name(file));
        tokio::fs::rename(partial_path(dir, file), dest).await?;
    }
    Ok(())
}

/// Downloads a model, or updates it if newer files are available.
pub async fn download_model(app: &tauri::AppHandle, model_id: &str) -> Result<()> {
    if DOWNLOAD_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        anyhow::bail!("Another model download is in progress");
    }

    let result = download_files(app, model_id).await;
    DOWNLOAD_IN_PROGRESS.store(false, Ordering::SeqCst);
    result
}

/// Makes sure a model can be used. Does not update a model that already works.
pub async fn ensure_model(app: &tauri::AppHandle, model_id: &str) -> Result<()> {
    if model_registry::model_ready(model_id) {
        return Ok(());
    }
    download_model(app, model_id).await
}

fn unload_model(model_id: &str) {
    let mut parakeet = PARAKEET_MODEL.lock();
    if parakeet.as_ref().is_some_and(|(id, _)| id == model_id) {
        *parakeet = None;
    }
    drop(parakeet);

    if model_registry::find_model(model_id).is_some_and(|m| m.engine == Engine::FastConformer) {
        *FASTCONFORMER.lock() = None;
    }

    let mut whisper = WHISPER_CTX.lock();
    if whisper.as_ref().is_some_and(|(id, _)| id == model_id) {
        *whisper = None;
    }
}

pub async fn delete_model(model_id: &str) -> Result<()> {
    if model_registry::find_model(model_id).is_none() {
        anyhow::bail!("Unknown model: {}", model_id);
    }

    unload_model(model_id);

    let dir = model_registry::model_dir(model_id);
    if dir.exists() {
        tokio::fs::remove_dir_all(&dir).await?;
    }
    Ok(())
}

// --- Parakeet engine ---

fn load_parakeet(model_id: &str) -> Result<()> {
    let mut lock = PARAKEET_MODEL.lock();
    if lock.as_ref().is_some_and(|(id, _)| id == model_id) {
        return Ok(());
    }
    // Free the previous model first so two are never in memory at once.
    *lock = None;

    let dir = model_registry::model_dir(model_id);
    // CPU on every platform. On Windows, DirectML ran these INT8 models 6x slower
    // than the CPU and failed on the current Parakeet v3 export.
    let model = ParakeetTDT::from_pretrained(&dir, None)
        .context("Failed to load Parakeet TDT model")?;
    eprintln!("[audioshift] Parakeet model loaded: {}", model_id);
    *lock = Some((model_id.to_string(), model));
    Ok(())
}

fn transcribe_parakeet(samples: Vec<f32>, model_id: &str) -> Result<String> {
    load_parakeet(model_id)?;
    let mut lock = PARAKEET_MODEL.lock();
    let (_, model) = lock.as_mut().context("Parakeet model not loaded")?;
    let result = model
        .transcribe_samples(samples, 16000, 1, Some(TimestampMode::Sentences))
        .map_err(|e| anyhow::anyhow!("{}", e))?;
    Ok(result.text)
}

// --- FastConformer engine ---

fn load_fastconformer(model_id: &str) -> Result<()> {
    let mut lock = FASTCONFORMER.lock();
    if lock.is_none() {
        *lock = Some(FastConformer::load(&model_registry::model_dir(model_id))?);
        eprintln!("[audioshift] FastConformer model loaded: {}", model_id);
    }
    Ok(())
}

fn transcribe_fastconformer(samples: &[f32], model_id: &str) -> Result<String> {
    load_fastconformer(model_id)?;
    let mut lock = FASTCONFORMER.lock();
    let model = lock.as_mut().context("FastConformer model not loaded")?;
    // Long recordings are split at pauses, because memory use grows quickly with length.
    let phrases = if samples.len() > crate::dictation::MAX_PHRASE_SAMPLES {
        crate::dictation::split_phrases(samples)
    } else {
        vec![samples.to_vec()]
    };
    let mut parts = Vec::new();
    for phrase in phrases {
        let text = model.transcribe(&phrase)?;
        if !text.is_empty() {
            parts.push(text);
        }
    }
    Ok(crate::numbers::format_numbers(&parts.join(" ")))
}

// --- Whisper engine ---

fn load_whisper(model_id: &str) -> Result<()> {
    let mut lock = WHISPER_CTX.lock();
    if let Some((ref id, _)) = *lock {
        if id == model_id {
            return Ok(());
        }
    }

    // Windows release builds of Whisper use AVX2 and would crash without it.
    #[cfg(all(windows, target_arch = "x86_64"))]
    anyhow::ensure!(
        std::arch::is_x86_feature_detected!("avx2"),
        "This computer's processor is too old for Whisper models. Use a Parakeet model instead."
    );

    let dir = model_registry::model_dir(model_id);
    let model_path = dir.join("model.bin");
    anyhow::ensure!(model_path.exists(), "Whisper model file not found: {:?}", model_path);

    let mut params = WhisperContextParameters::default();
    params.use_gpu(true);
    params.flash_attn(true);

    let ctx = WhisperContext::new_with_params(
        model_path.to_str().context("Invalid model path")?,
        params,
    )
    .map_err(|e| anyhow::anyhow!("Failed to load Whisper model: {}", e))?;

    eprintln!("[audioshift] Whisper model loaded: {}", model_id);
    *lock = Some((model_id.to_string(), ctx));
    Ok(())
}

fn transcribe_whisper(
    samples: Vec<f32>,
    model_id: String,
    language: Option<String>,
    translate: bool,
    prompt: Option<&str>,
) -> Result<String> {
    load_whisper(&model_id)?;

    let lock = WHISPER_CTX.lock();
    let (_, ctx) = lock.as_ref().context("Whisper context not loaded")?;

    let mut state = ctx.create_state()
        .map_err(|e| anyhow::anyhow!("Failed to create Whisper state: {}", e))?;

    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_n_threads(num_cpus::get().min(8) as i32);
    params.set_language(language.as_deref());
    params.set_translate(translate);
    if let Some(prompt) = prompt {
        // whisper-rs panics on NUL bytes
        params.set_initial_prompt(&prompt.replace('\0', ""));
    }
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_suppress_blank(true);
    params.set_suppress_nst(true);

    state.full(params, &samples)
        .map_err(|e| anyhow::anyhow!("Whisper transcription failed: {}", e))?;

    let num_segments = state.full_n_segments();
    let mut text = String::new();
    for i in 0..num_segments {
        if let Some(segment) = state.get_segment(i) {
            if let Ok(s) = segment.to_str() {
                text.push_str(s);
            }
        }
    }

    Ok(text.trim().to_string())
}

// --- Preload ---

/// Preload a model into memory in the background so the first transcription is instant.
/// Safe to call even if the model isn't downloaded yet (just returns Ok).
pub fn preload_model(model_id: &str) -> Result<()> {
    let def = match model_registry::find_model(model_id) {
        Some(d) => d,
        None => return Ok(()),
    };

    if !model_registry::model_ready(model_id) {
        return Ok(());
    }

    match def.engine {
        Engine::Parakeet => load_parakeet(model_id)?,
        Engine::Whisper => load_whisper(model_id)?,
        Engine::FastConformer => load_fastconformer(model_id)?,
    }

    eprintln!("[audioshift] Model preloaded: {}", model_id);
    Ok(())
}

/// Transcribes one phrase of continuous dictation. Blocks the calling thread.
pub fn transcribe_phrase(
    mut samples: Vec<f32>,
    model_id: &str,
    language: Option<String>,
    prompt: &str,
) -> Result<String> {
    let def = model_registry::find_model(model_id)
        .with_context(|| format!("Unknown model: {}", model_id))?;
    match def.engine {
        Engine::Parakeet => transcribe_parakeet(samples, model_id),
        Engine::FastConformer => transcribe_fastconformer(&samples, model_id),
        Engine::Whisper => {
            // Whisper skips clips shorter than a second.
            samples.resize(samples.len().max(17_600), 0.0);
            transcribe_whisper(samples, model_id.to_string(), language, false, Some(prompt))
        }
    }
}

// --- Public transcribe entry point ---

pub async fn transcribe_from_samples(
    app: &tauri::AppHandle,
    samples: Vec<f32>,
    model_id: &str,
    language: Option<String>,
    translate: bool,
) -> Result<String> {
    ensure_model(app, model_id).await?;

    let _ = app.emit("status-changed", "transcribing");

    let def = model_registry::find_model(model_id)
        .with_context(|| format!("Unknown model: {}", model_id))?;

    let result = match def.engine {
        Engine::Parakeet => {
            let mid = model_id.to_string();
            tokio::task::spawn_blocking(move || transcribe_parakeet(samples, &mid)).await??
        }
        Engine::FastConformer => {
            let mid = model_id.to_string();
            tokio::task::spawn_blocking(move || transcribe_fastconformer(&samples, &mid)).await??
        }
        Engine::Whisper => {
            let mid = model_id.to_string();
            tokio::task::spawn_blocking(move || transcribe_whisper(samples, mid, language, translate, None)).await??
        }
    };

    Ok(result)
}
