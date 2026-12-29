use crate::{dictation, escape_monitor, frontmost, history, model_registry, paster, recorder, state, transcriber};
use crate::state::AppState;
use tauri::{Emitter, Manager};
use tauri_plugin_store::StoreExt;

const DEFAULT_FILLER_WORDS: &[&str] = &[
    "um", "uh", "er", "ah", "eh", "umm", "uhh", "err", "ahh", "ehh",
    "hmm", "hm", "mm", "mmm", "erm", "urm", "ugh",
];

fn set_status_and_emit(app: &tauri::AppHandle, app_state: &AppState, status: state::Status) {
    app_state.set_status(status);
    let _ = app.emit("status-changed", status.to_string());
}

struct StatusReset<'a> {
    app: &'a tauri::AppHandle,
    app_state: &'a AppState,
}

impl Drop for StatusReset<'_> {
    fn drop(&mut self) {
        set_status_and_emit(self.app, self.app_state, state::Status::Idle);
    }
}

pub fn remove_filler_words(text: &str, fillers: &[String]) -> String {
    if fillers.is_empty() {
        return text.to_string();
    }
    // Build alternation: match whole words (case-insensitive), optionally followed by punctuation
    let alts: Vec<String> = fillers.iter().map(|w| regex::escape(w)).collect();
    let pattern = format!(r"(?i)\b(?:{})\b[,;:]?\s*", alts.join("|"));
    let re = regex::Regex::new(&pattern).unwrap();
    let result = re.replace_all(text, "").to_string();
    // Collapse multiple spaces and trim
    let result = regex::Regex::new(r"  +").unwrap().replace_all(&result, " ");
    result.trim().to_string()
}

#[tauri::command]
pub fn emit_to_all(app: tauri::AppHandle, event: String, payload: Option<serde_json::Value>) {
    match payload {
        Some(p) => { let _ = app.emit(&event, p); }
        None => { let _ = app.emit(&event, ()); }
    }
}

#[tauri::command]
pub fn get_theme_settings(app: tauri::AppHandle) -> (String, String) {
    let store = app.store("settings.json").ok();
    let mode = store
        .as_ref()
        .and_then(|s| s.get("themeMode"))
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| "system".to_string());
    let accent = store
        .as_ref()
        .and_then(|s| s.get("accentColor"))
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| "orange".to_string());
    (mode, accent)
}

#[tauri::command]
pub fn save_window_geometry(app: tauri::AppHandle, key: String, x: f64, y: f64, w: f64, h: f64) {
    if let Ok(store) = app.store("settings.json") {
        store.set(&key, serde_json::json!({ "x": x, "y": y, "w": w, "h": h }));
    }
}

#[tauri::command]
pub fn get_input_devices() -> Vec<String> {
    recorder::list_input_devices()
}

#[tauri::command]
pub async fn start_monitor(app: tauri::AppHandle, device: Option<String>) -> Result<(), String> {
    recorder::start_monitor(&app, device.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn stop_monitor() {
    recorder::stop_monitor();
}

#[tauri::command]
pub fn get_app_status(state: tauri::State<'_, AppState>) -> String {
    state.status().to_string()
}

#[tauri::command]
pub async fn start_recording(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let store = app.store("settings.json").ok();
    let device_name = store
        .as_ref()
        .and_then(|s| s.get("inputDevice"))
        .and_then(|v| v.as_str().map(String::from))
        .filter(|name| name != "default");

    if let Some(store) = &store {
        let continuous = store.get("continuousDictation").and_then(|v| v.as_bool()).unwrap_or(false);
        let model_id = get_live_model(app.clone());
        // Without a model, use the normal flow, which downloads it.
        if continuous && model_registry::model_ready(&model_id) {
            // No Escape monitor: Escape is a normal key in the document being written.
            let result = dictation::start_from_settings(&app, store, device_name.as_deref(), model_id)
                .map_err(|e| format!("{:#}", e));
            if let Err(message) = &result {
                let _ = app.emit("dictation-error", message);
            }
            return result;
        }
    }

    recorder::start_recording(&app, &state, device_name.as_deref()).map_err(|e| e.to_string())?;
    escape_monitor::start(&app);
    Ok(())
}

#[tauri::command]
pub async fn stop_recording(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    auto_paste: bool,
) -> Result<String, String> {
    if dictation::is_active() {
        set_status_and_emit(&app, &state, state::Status::Transcribing);
        let _reset_status = StatusReset { app: &app, app_state: &state };
        tokio::task::spawn_blocking(dictation::stop)
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        return Ok(String::new());
    }

    // Capture frontmost app before any processing
    let (app_name, window_title) = frontmost::get_frontmost_app();

    escape_monitor::stop();
    let samples = match recorder::stop_recording(&state) {
        Ok(samples) => samples,
        Err(e) => {
            set_status_and_emit(&app, &state, state::Status::Idle);
            return Err(e.to_string());
        }
    };

    set_status_and_emit(&app, &state, state::Status::Transcribing);
    let _reset_status = StatusReset {
        app: &app,
        app_state: &state,
    };

    let store = app.store("settings.json").ok();

    let live_model = store
        .as_ref()
        .and_then(|s| s.get("liveModel"))
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| model_registry::DEFAULT_MODEL_ID.to_string());

    // Read language settings (only meaningful for Whisper models)
    let language = store
        .as_ref()
        .and_then(|s| s.get("transcriptionLanguage"))
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| "auto".to_string());
    let language = if language == "auto" { None } else { Some(language) };

    let translate = store
        .as_ref()
        .and_then(|s| s.get("translateToEnglish"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let save_history = store
        .as_ref()
        .and_then(|s| s.get("saveHistory"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    // Clone samples before transcription (transcriber consumes them) so we can save audio
    let samples_for_save = if save_history { Some(samples.clone()) } else { None };
    let duration_ms = (samples.len() as u64 * 1000) / 16000;

    let transcribe_start = std::time::Instant::now();
    let text = transcriber::transcribe_from_samples(&app, samples, &live_model, language.clone(), translate)
        .await
        .map_err(|e| e.to_string())?;
    let processing_time_ms = transcribe_start.elapsed().as_millis() as u64;

    // Strip filler words if enabled
    let text = {
        let remove = store
            .as_ref()
            .and_then(|s| s.get("removeFillerWords"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if remove {
            let fillers: Vec<String> = store
                .as_ref()
                .and_then(|s| s.get("fillerWords"))
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_else(|| DEFAULT_FILLER_WORDS.iter().map(|s| s.to_string()).collect());
            remove_filler_words(&text, &fillers)
        } else {
            text
        }
    };

    if !text.is_empty() {
        if save_history {
            if let Some(audio_samples) = samples_for_save {
                history::add_entry(&app, history::RecordingInfo {
                    samples: audio_samples,
                    text: text.clone(),
                    app_name,
                    window_title,
                    duration_ms,
                    processing_time_ms,
                    model_id: live_model.clone(),
                    language,
                    translate,
                });
            }
        }

        if auto_paste {
            paster::paste_text(&text).map_err(|e| e.to_string())?;
        } else {
            paster::copy_to_clipboard(&text).map_err(|e| e.to_string())?;
        }
    }

    // Emit result for listeners (e.g. onboarding test)
    let _ = app.emit("transcription-complete", &text);

    Ok(text)
}

#[tauri::command]
pub async fn cancel_recording(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    escape_monitor::stop();
    recorder::cancel_recording(&state).map_err(|e| e.to_string())?;
    let _ = app.emit("status-changed", "idle");
    Ok(())
}

#[tauri::command]
pub fn start_overlay_dismiss_monitor(app: tauri::AppHandle) {
    escape_monitor::start_dismiss(&app);
}

#[tauri::command]
pub fn stop_overlay_dismiss_monitor() {
    escape_monitor::stop_dismiss();
}

#[tauri::command]
pub fn get_current_hotkey(state: tauri::State<'_, AppState>) -> String {
    state.hotkey()
}

#[tauri::command]
pub fn set_hotkey(app: tauri::AppHandle, state: tauri::State<'_, AppState>, shortcut: String) -> Result<(), String> {
    crate::hotkey::update_hotkey(&app, &shortcut).map_err(|e| e.to_string())?;
    state.set_hotkey(shortcut);
    Ok(())
}

#[tauri::command]
pub fn check_microphone_permission() -> String {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn check_mic_auth_status() -> i32;
        }
        let status = unsafe { check_mic_auth_status() };
        match status {
            3 => "granted".to_string(),
            0 => "not_determined".to_string(),
            _ => "denied".to_string(),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        "granted".to_string()
    }
}

#[tauri::command]
pub fn request_microphone_permission() {
    #[cfg(target_os = "macos")]
    {
        let status = check_microphone_permission();
        if status == "not_determined" {
            // First time: show the native macOS permission prompt
            extern "C" {
                fn request_mic_access();
            }
            unsafe { request_mic_access(); }
        } else if status != "granted" {
            // Already denied/toggled off: open System Settings
            open_privacy_settings("microphone".to_string());
        }
    }
}

#[tauri::command]
pub fn check_paste_permission() -> String {
    #[cfg(target_os = "macos")]
    {
        // Check Accessibility TCC via raw FFI (no macos-accessibility-client crate).
        // AXIsProcessTrustedWithOptions(prompt=false) gives fresh, uncached results.
        use core_foundation::boolean::CFBoolean;
        use core_foundation::dictionary::CFDictionary;
        use core_foundation::string::CFString;
        use core_foundation::base::TCFType;

        extern "C" {
            fn AXIsProcessTrustedWithOptions(options: *const std::ffi::c_void) -> bool;
        }

        let ax_trusted = unsafe {
            let key = CFString::new("AXTrustedCheckOptionPrompt");
            let dict: CFDictionary<CFString, CFBoolean> =
                CFDictionary::from_CFType_pairs(&[(key, CFBoolean::false_value())]);
            AXIsProcessTrustedWithOptions(dict.as_concrete_TypeRef().cast())
        };
        if ax_trusted {
            return "granted".to_string();
        }

        // Also check PostEvent (Input Monitoring) — CGEventPost works with either
        // permission. CGPreflightPostEventAccess() is macOS 15+; use dlsym for compat.
        extern "C" {
            fn dlsym(handle: *mut std::ffi::c_void, symbol: *const i8) -> *mut std::ffi::c_void;
        }
        const RTLD_DEFAULT: *mut std::ffi::c_void = -2isize as *mut std::ffi::c_void;

        let post_ok = unsafe {
            let sym = dlsym(
                RTLD_DEFAULT,
                b"CGPreflightPostEventAccess\0".as_ptr().cast(),
            );
            if sym.is_null() {
                false
            } else {
                let func: extern "C" fn() -> bool = std::mem::transmute(sym);
                func()
            }
        };
        if post_ok { "granted".to_string() } else { "denied".to_string() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        "granted".to_string()
    }
}

#[tauri::command]
pub fn request_paste_permission() -> String {
    #[cfg(target_os = "macos")]
    {
        let status = check_paste_permission();
        if status == "granted" {
            return "granted".to_string();
        }
        // CGRequestPostEventAccess() triggers the native TCC prompt for kTCCServicePostEvent.
        // If already denied, fall back to opening the Input Monitoring pane in System Settings.
        extern "C" {
            fn CGRequestPostEventAccess() -> bool;
        }
        let granted = unsafe { CGRequestPostEventAccess() };
        if granted {
            return "granted".to_string();
        }
        open_privacy_settings("accessibility".to_string());
        "denied".to_string()
    }
    #[cfg(not(target_os = "macos"))]
    {
        "granted".to_string()
    }
}

#[tauri::command]
pub fn get_history(app: tauri::AppHandle) -> Result<Vec<history::HistoryEntry>, String> {
    history::get_entries(&app)
}

#[tauri::command]
pub fn delete_history_entry(app: tauri::AppHandle, id: String) {
    history::delete_entry(&app, &id);
}

/// Async, because creating a window from a sync command deadlocks on Windows.
#[tauri::command]
pub async fn open_history_window(app: tauri::AppHandle) -> Result<(), String> {
    crate::windows::create_history_window(&app).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clear_history(app: tauri::AppHandle) {
    history::clear_entries(&app);
}

#[tauri::command]
pub fn set_dock_visible(app: tauri::AppHandle, visible: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        app.set_dock_visibility(visible).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, visible);
        Ok(())
    }
}

#[tauri::command]
#[allow(unused_variables)]
pub fn open_privacy_settings(pane: String) {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::NSString;

        let url = match pane.as_str() {
            "microphone" => "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
            "accessibility" => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
            "input-monitoring" => "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent",
            "files-and-folders" => "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders",
            _ => return,
        };

        unsafe {
            let url_ns = NSString::from_str(url);
            let nsurl: *mut objc2::runtime::AnyObject =
                objc2::msg_send![objc2::class!(NSURL), URLWithString: &*url_ns];
            if !nsurl.is_null() {
                let workspace: *mut objc2::runtime::AnyObject =
                    objc2::msg_send![objc2::class!(NSWorkspace), sharedWorkspace];
                let _: bool = objc2::msg_send![workspace, openURL: nsurl];
            }
        }
    }
}

#[derive(serde::Serialize)]
pub struct WorkArea {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[tauri::command]
pub fn get_work_area_at_cursor() -> Option<WorkArea> {
    #[cfg(target_os = "macos")]
    {
        macos_work_area_at_cursor()
    }
    #[cfg(target_os = "windows")]
    {
        windows_work_area_at_cursor()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

#[cfg(target_os = "windows")]
fn windows_work_area_at_cursor() -> Option<WorkArea> {
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, GetMonitorInfoW, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    use windows::Win32::Foundation::POINT;

    unsafe {
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor).ok()?;  // returns Result<()>

        let hmonitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(hmonitor, &mut info).ok().ok()?;  // returns BOOL

        let rc = info.rcWork;
        Some(WorkArea {
            x: rc.left as f64,
            y: rc.top as f64,
            width: (rc.right - rc.left) as f64,
            height: (rc.bottom - rc.top) as f64,
        })
    }
}

#[cfg(target_os = "macos")]
fn macos_work_area_at_cursor() -> Option<WorkArea> {
    #[repr(C)]
    struct ScreenRect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    extern "C" {
        fn get_usable_bounds_at_cursor() -> ScreenRect;
    }

    let r = unsafe { get_usable_bounds_at_cursor() };
    Some(WorkArea {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
    })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatusEntry {
    id: String,
    name: String,
    engine: model_registry::Engine,
    description: String,
    author: &'static str,
    source_repo: &'static str,
    files_repo: &'static str,
    license: &'static str,
    size_label: String,
    ready: bool,
    update_available: bool,
    disk_size: u64,
    path: String,
}

#[tauri::command]
pub fn get_all_models_status() -> Vec<ModelStatusEntry> {
    model_registry::MODELS
        .iter()
        .map(|m| ModelStatusEntry {
            id: m.id.to_string(),
            name: m.name.to_string(),
            engine: m.engine,
            description: m.description.to_string(),
            author: m.author,
            source_repo: m.source_repo,
            files_repo: m.files_repo(),
            license: m.license,
            size_label: model_registry::size_label(m.total_bytes()),
            ready: model_registry::model_ready(m.id),
            update_available: model_registry::model_update_available(m.id),
            disk_size: model_registry::model_disk_size(m.id),
            path: model_registry::model_dir(m.id).to_string_lossy().to_string(),
        })
        .collect()
}

#[tauri::command]
pub async fn download_model(app: tauri::AppHandle, model_id: String) -> Result<(), String> {
    transcriber::download_model(&app, &model_id).await.map_err(|e| format!("{:#}", e))?;

    // Loading a model that is not in use would evict the one that is.
    if get_live_model(app.clone()) != model_id {
        return Ok(());
    }

    // Preload into memory so first transcription (e.g. onboarding test) is instant
    let handle = app.clone();
    let mid = model_id.clone();
    let _ = app.emit("model-preload-start", &model_id);
    tauri::async_runtime::spawn(async move {
        tokio::task::spawn_blocking(move || {
            if let Err(e) = transcriber::preload_model(&mid) {
                eprintln!("[audioshift] Model preload after download failed: {}", e);
            }
        }).await.ok();
        let _ = handle.emit("model-preload-done", ());
    });

    Ok(())
}

#[tauri::command]
pub async fn delete_model(model_id: String) -> Result<(), String> {
    transcriber::delete_model(&model_id).await.map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
pub struct OnboardingStatus {
    model_ready: bool,
    mic_granted: bool,
    paste_granted: bool,
}

#[tauri::command]
pub fn check_onboarding_needed() -> OnboardingStatus {
    let mic = check_microphone_permission();
    let paste = check_paste_permission();
    OnboardingStatus {
        model_ready: model_registry::any_model_ready(),
        mic_granted: mic == "granted",
        paste_granted: paste == "granted",
    }
}

#[tauri::command]
pub fn get_live_model(app: tauri::AppHandle) -> String {
    app.store("settings.json")
        .ok()
        .and_then(|s| s.get("liveModel"))
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| model_registry::DEFAULT_MODEL_ID.to_string())
}

#[tauri::command]
pub fn set_live_model(app: tauri::AppHandle, model_id: String) -> Result<(), String> {
    let store = app.store("settings.json").map_err(|e| e.to_string())?;
    store.set("liveModel", serde_json::json!(model_id));
    let _ = app.emit("live-model-changed", &model_id);

    // Preload in background so first transcription is instant
    let handle = app.clone();
    let mid = model_id.clone();
    let _ = app.emit("model-preload-start", &model_id);
    tauri::async_runtime::spawn(async move {
        tokio::task::spawn_blocking(move || {
            if let Err(e) = transcriber::preload_model(&mid) {
                eprintln!("[audioshift] Model preload failed: {}", e);
            }
        }).await.ok();
        let _ = handle.emit("model-preload-done", ());
    });

    Ok(())
}

#[tauri::command]
pub fn get_transcription_language(app: tauri::AppHandle) -> String {
    app.store("settings.json")
        .ok()
        .and_then(|s| s.get("transcriptionLanguage"))
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| "auto".to_string())
}

#[tauri::command]
pub fn set_transcription_language(app: tauri::AppHandle, language: String) -> Result<(), String> {
    let store = app.store("settings.json").map_err(|e| e.to_string())?;
    store.set("transcriptionLanguage", serde_json::json!(language));
    let _ = app.emit("transcription-language-changed", &language);
    Ok(())
}

#[tauri::command]
pub fn get_translate_to_english(app: tauri::AppHandle) -> bool {
    app.store("settings.json")
        .ok()
        .and_then(|s| s.get("translateToEnglish"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

#[tauri::command]
pub fn set_translate_to_english(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    let store = app.store("settings.json").map_err(|e| e.to_string())?;
    store.set("translateToEnglish", serde_json::json!(enabled));
    let _ = app.emit("translate-to-english-changed", enabled);
    Ok(())
}

#[tauri::command]
pub fn is_download_in_progress() -> bool {
    transcriber::is_downloading()
}

#[tauri::command]
pub fn complete_onboarding(app: tauri::AppHandle) {
    if let Ok(store) = app.store("settings.json") {
        let _ = store.set("onboardingCompleted", serde_json::json!(true));

        // Seed default settings so every key has an explicit initial value.
        // Only write keys that don't already exist (user may have changed
        // settings during onboarding, e.g. model selection).
        let defaults = serde_json::json!({
            "themeMode": "system",
            "accentColor": "orange",
            "showInDock": true,
            "startSound": "none",
            "overlayPosition": "top-center",
            "overlayTheme": "default",
            "pasteMode": "auto",
            "inputDevice": "default",
            "liveModel": model_registry::DEFAULT_MODEL_ID,
            "transcriptionLanguage": "auto",
            "translateToEnglish": false,
            "saveHistory": true,
            "removeFillerWords": true,
            "fillerWords": DEFAULT_FILLER_WORDS,
            "autoUpdate": true,
            "hotkey": crate::hotkey::default_hotkey(),
        });

        if let Some(obj) = defaults.as_object() {
            for (key, value) in obj {
                if store.get(key).is_none() {
                    let _ = store.set(key, value.clone());
                }
            }
        }
    }

    // Destroy onboarding window after a delay so WebKit's pending run loop tasks
    // (e.g. dispatchSetObscuredContentInsets) drain before the WebPageProxy is freed.
    // JS side already called window.hide() for instant visual feedback.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if let Some(win) = app.get_webview_window("onboarding") {
            let _ = win.destroy();
        }
    });
}

#[tauri::command]
pub fn show_onboarding(app: tauri::AppHandle) {
    let _ = crate::windows::create_onboarding_window(&app);
}

#[tauri::command]
pub fn restart_app(app: tauri::AppHandle) {
    // Delay restart to avoid deadlock when called from IPC handler
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        app.restart();
    });
}

#[tauri::command]
pub fn set_overlay_corner_radius(window: tauri::WebviewWindow, radius: f64) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        window
            .with_webview(move |webview| {
                unsafe {
                    use objc2::runtime::AnyObject;

                    let ns_window: *mut AnyObject = webview.ns_window().cast();
                    let clear: *mut AnyObject = objc2::msg_send![objc2::class!(NSColor), clearColor];

                    // NSWindow transparency (deferred from creation to avoid WebKit race)
                    let _: () = objc2::msg_send![ns_window, setOpaque: false];
                    let _: () = objc2::msg_send![ns_window, setBackgroundColor: clear];
                    let _: () = objc2::msg_send![ns_window, setHasShadow: true];

                    // Content view layer — clear background + rounded mask
                    let content_view: *mut AnyObject = objc2::msg_send![ns_window, contentView];
                    let _: () = objc2::msg_send![content_view, setWantsLayer: true];
                    let layer: *mut AnyObject = objc2::msg_send![content_view, layer];
                    if !layer.is_null() {
                        let clear_cg: *mut AnyObject = objc2::msg_send![clear, CGColor];
                        let _: () = objc2::msg_send![layer, setBackgroundColor: clear_cg];
                        let _: () = objc2::msg_send![layer, setCornerRadius: radius];
                        let _: () = objc2::msg_send![layer, setMasksToBounds: true];
                    }

                    // WKWebView transparency
                    let wk_webview: *mut AnyObject = webview.inner().cast();
                    let _: () = objc2::msg_send![wk_webview, setOpaque: false];
                    let _: () = objc2::msg_send![wk_webview, setUnderPageBackgroundColor: clear];
                }
            })
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, radius);
    Ok(())
}

#[tauri::command]
pub fn get_filler_words(app: tauri::AppHandle) -> Vec<String> {
    app.store("settings.json")
        .ok()
        .and_then(|s| s.get("fillerWords"))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_else(|| DEFAULT_FILLER_WORDS.iter().map(|s| s.to_string()).collect())
}

#[tauri::command]
pub fn set_filler_words(app: tauri::AppHandle, words: Vec<String>) -> Result<(), String> {
    let store = app.store("settings.json").map_err(|e| e.to_string())?;
    store.set("fillerWords", serde_json::json!(words));
    Ok(())
}

#[tauri::command]
pub fn get_build_variant() -> String {
    "direct".to_string()
}
