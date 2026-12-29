//! Continuous dictation: records until stopped, and inserts each phrase at the
//! cursor when the speaker pauses. Nothing is written to disk unless saving to history is on.

use anyhow::{Context, Result};
use parking_lot::Mutex;
use regex::Regex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;
use crate::{frontmost, history, paster, recorder, transcriber};

const SAMPLE_RATE: usize = 16000;
const FRAME: usize = SAMPLE_RATE * 30 / 1000;
/// A pause this long ends a phrase.
const PAUSE_FRAMES: usize = 20; // 600 ms
/// Whisper needs longer phrases to be accurate, so it waits for a longer pause.
const WHISPER_PAUSE_FRAMES: usize = 30; // 900 ms
/// Shorter sounds (clicks, coughs) are ignored.
const MIN_VOICED_FRAMES: usize = 7; // 210 ms
/// Audio kept from before speech was detected, so first consonants survive.
const PREROLL_FRAMES: usize = 12; // 360 ms
/// Whisper works on 30 s windows, so longer phrases are cut at a quiet point.
const MAX_FRAMES: usize = 800; // 24 s
pub const MAX_PHRASE_SAMPLES: usize = MAX_FRAMES * FRAME;
const CUT_SEARCH_FRAMES: usize = 200; // 6 s
/// Low enough for speech from a quiet microphone. In a louder room the noise level decides.
const MIN_THRESHOLD: f32 = 0.0005;
const PROMPT_CONTEXT_CHARS: usize = 200;

pub struct Config {
    pub model_id: String,
    pub language: Option<String>,
    /// (heard, written) pairs.
    pub corrections: Vec<(String, String)>,
    pub filler_words: Vec<String>,
    pub auto_paste: bool,
    pub save_history: bool,
}

struct Session {
    stop: std::sync::Arc<AtomicBool>,
    worker: JoinHandle<()>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

pub fn is_active() -> bool {
    SESSION.lock().is_some()
}

pub fn start(app: &AppHandle, device: Option<&str>, config: Config) -> Result<()> {
    let mut session = SESSION.lock();
    anyhow::ensure!(session.is_none(), "Dictation is already running");
    let is_whisper = crate::model_registry::find_model(&config.model_id)
        .is_some_and(|m| m.engine == crate::model_registry::Engine::Whisper);
    if is_whisper && config.language.is_none() {
        // On phrases of a few seconds, auto-detect picks a wrong language about half the time.
        anyhow::bail!("Select a transcription language to use continuous dictation with Whisper");
    }

    if config.auto_paste && crate::commands::check_paste_permission() != "granted" {
        crate::commands::request_paste_permission();
        anyhow::bail!("Allow AudioShift under Accessibility in System Settings, then start again");
    }

    // Remember the document before anything of ours is on screen.
    let target = frontmost::focus_target();
    let source = frontmost::get_frontmost_app();
    recorder::start_recording(app, &app.state::<AppState>(), device)?;

    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<Vec<f32>>();

    let pause_frames = if is_whisper { WHISPER_PAUSE_FRAMES } else { PAUSE_FRAMES };
    let (capture_app, capture_stop) = (app.clone(), stop.clone());
    thread::spawn(move || {
        let state = capture_app.state::<AppState>();
        let mut segmenter = Segmenter::new(pause_frames);
        loop {
            // Read the flag first so audio recorded before the stop is still drained.
            let stopping = capture_stop.load(Ordering::SeqCst);
            if stopping {
                recorder::close_stream();
            }
            let samples = std::mem::take(&mut *state.audio_buffer.lock());
            for phrase in segmenter.push(&samples) {
                let _ = tx.send(phrase);
            }
            if stopping {
                if let Some(phrase) = segmenter.finish() {
                    let _ = tx.send(phrase);
                }
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    });

    let worker_app = app.clone();
    let worker = thread::spawn(move || run_worker(worker_app, rx, config, target, source));
    *session = Some(Session { stop, worker });
    emit_state(app, true, false, None);
    Ok(())
}

/// Stops recording and waits until the remaining phrases are inserted.
pub fn stop() -> Result<()> {
    let Some(session) = SESSION.lock().take() else {
        return Ok(());
    };
    session.stop.store(true, Ordering::SeqCst);
    session.worker.join().map_err(|_| anyhow::anyhow!("Dictation worker crashed"))
}

fn emit_state(app: &AppHandle, active: bool, held: bool, error: Option<&str>) {
    let _ = app.emit(
        "dictation-changed",
        serde_json::json!({ "active": active, "held": held, "error": error }),
    );
}

fn run_worker(
    app: AppHandle,
    rx: mpsc::Receiver<Vec<f32>>,
    config: Config,
    target: Option<isize>,
    (app_name, window_title): (Option<String>, Option<String>),
) {
    let mut written = String::new();
    let mut pending = String::new();
    let mut error: Option<String> = None;
    let mut was_held = false;
    // Filled only when saving to history.
    let mut spoken: Vec<f32> = Vec::new();
    let mut processing = Duration::ZERO;

    loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(samples) => {
                if config.save_history {
                    spoken.extend_from_slice(&samples);
                }
                let started = std::time::Instant::now();
                let prompt = build_prompt(&config.corrections, &written, &pending);
                match transcriber::transcribe_phrase(
                    samples,
                    &config.model_id,
                    config.language.clone(),
                    &prompt,
                ) {
                    Ok(raw) => {
                        let text = clean_phrase(&raw, &config);
                        let before = if pending.is_empty() { &written } else { &pending };
                        let joined = join_phrase(before, &text);
                        pending.push_str(&joined);
                    }
                    Err(e) => {
                        // The speaker must know that something they said is missing.
                        eprintln!("[audioshift] Dictation phrase failed: {:#}", e);
                        error = Some("A phrase could not be transcribed".into());
                        emit_state(&app, true, was_held, error.as_deref());
                    }
                }
                processing += started.elapsed();
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        let held = config.auto_paste && !insert_pending(&mut pending, &mut written, target, &mut error);
        if held != was_held {
            was_held = held;
            emit_state(&app, true, held, error.as_deref());
        }
    }

    if config.auto_paste {
        insert_pending(&mut pending, &mut written, target, &mut error);
        paster::clear_private();
    }
    let full_text = format!("{written}{pending}").trim().to_string();
    if config.save_history && !full_text.is_empty() {
        let info = history::RecordingInfo {
            duration_ms: (spoken.len() * 1000 / SAMPLE_RATE) as u64,
            samples: spoken,
            text: full_text,
            app_name,
            window_title,
            processing_time_ms: processing.as_millis() as u64,
            model_id: config.model_id.clone(),
            language: config.language.clone(),
            translate: false,
        };
        let app = app.clone();
        thread::spawn(move || history::add_entry(&app, info));
    }
    // Not inserted, because another window was active or auto-paste is off.
    if !pending.is_empty() {
        let text = pending.trim().to_string();
        match paster::copy_to_clipboard(&text) {
            Ok(()) => {
                let _ = app.emit("transcription-complete", &text);
            }
            Err(e) => error = Some(e.to_string()),
        }
    }
    emit_state(&app, false, false, error.as_deref());
}

/// Inserts waiting text if the original window is active. Returns false if text is still waiting.
fn insert_pending(
    pending: &mut String,
    written: &mut String,
    target: Option<isize>,
    error: &mut Option<String>,
) -> bool {
    if pending.is_empty() {
        return true;
    }
    if target.is_none() || frontmost::focus_target() != target {
        return false;
    }
    match paster::paste_private(pending) {
        Ok(()) => {
            written.push_str(pending);
            pending.clear();
            true
        }
        Err(e) => {
            *error = Some(e.to_string());
            false
        }
    }
}

// --- Text ---

fn clean_phrase(raw: &str, config: &Config) -> String {
    let mut text = raw.trim().to_string();
    if !config.filler_words.is_empty() {
        text = crate::commands::remove_filler_words(&text, &config.filler_words);
    }
    if is_subtitle_artifact(&text) {
        return String::new();
    }
    let text = apply_corrections(&text, &config.corrections);
    match spoken_punctuation(&text) {
        Some(mark) => mark.to_string(),
        None => apply_commands(&text),
    }
}

/// "Tačka" said on its own is punctuation. Inside a phrase it can be a normal word.
fn spoken_punctuation(phrase: &str) -> Option<&'static str> {
    let word = phrase.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    match word.as_str() {
        "tačka" | "točka" | "full stop" | "period" => Some("."),
        "zarez" | "comma" => Some(","),
        "upitnik" | "question mark" => Some("?"),
        "dvotačka" | "dvotočka" | "colon" => Some(":"),
        _ => None,
    }
}

fn apply_corrections(text: &str, corrections: &[(String, String)]) -> String {
    let mut out = text.to_string();
    for (heard, written) in corrections {
        let heard = heard.trim();
        if heard.is_empty() {
            continue;
        }
        if let Ok(re) = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(heard))) {
            out = re.replace_all(&out, regex::NoExpand(written.trim())).into_owned();
        }
    }
    out
}

/// Replaces spoken layout commands. A command only counts when it stands alone
/// between pauses or punctuation, so "novi redovi" or "a new line of drugs" stay text.
fn apply_commands(text: &str) -> String {
    let commands = [
        (r"new paragraph|novi (?:pasus|paragraf|odlomak)", "\n\n"),
        (r"new line|novi (?:red|redak)", "\n"),
    ];
    let mut out = text.to_string();
    for (pattern, replacement) in commands {
        let re = Regex::new(&format!(r"(?i)(^|[.!?,:;\n])\s*(?:{pattern})\s*(?:[.!?,:;]+\s*|$)"))
            .expect("valid command pattern");
        out = re.replace_all(&out, format!("${{1}}{replacement}")).into_owned();
    }
    out
}

/// Whisper learned from subtitles and can produce these lines from background noise.
fn is_subtitle_artifact(text: &str) -> bool {
    let plain: String = text
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    matches!(
        plain.trim(),
        "hvala što pratite kanal"
            | "hvala što pratite"
            | "hvala na gledanju"
            | "hvala što ste gledali"
            | "thanks for watching"
            | "thank you for watching"
    )
}

fn join_phrase(before: &str, phrase: &str) -> String {
    if phrase.is_empty() {
        return String::new();
    }
    let starts_sentence = before.trim_end_matches(' ').chars().last().is_none_or(|c| ".!?\n".contains(c));
    let phrase = if starts_sentence { capitalize(phrase) } else { phrase.to_string() };
    let no_space = before.is_empty()
        || before.ends_with(char::is_whitespace)
        || phrase.starts_with(|c: char| c.is_whitespace() || ".,!?:;)".contains(c));
    if no_space { phrase } else { format!(" {phrase}") }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
}

/// Hints for Whisper: the user's own terms, then the end of the text so far.
fn build_prompt(corrections: &[(String, String)], written: &str, pending: &str) -> String {
    let terms: Vec<&str> = corrections.iter().map(|(_, w)| w.trim()).filter(|w| !w.is_empty()).collect();
    let mut prompt = String::new();
    if !terms.is_empty() {
        prompt.push_str(&terms.join(", "));
        prompt.push_str(". ");
    }
    let context = format!("{written}{pending}").replace('\n', " ");
    let skip = context.chars().count().saturating_sub(PROMPT_CONTEXT_CHARS);
    prompt.extend(context.chars().skip(skip));
    prompt
}

// --- Splitting audio into phrases ---

/// Splits audio at pauses, using a loudness threshold that follows the room's noise level.
struct Segmenter {
    rest: Vec<f32>,
    frames: Vec<(f32, Vec<f32>)>,
    noise: f32,
    voiced: usize,
    silent_run: usize,
    pause_frames: usize,
}

impl Segmenter {
    fn new(pause_frames: usize) -> Self {
        Self { rest: Vec::new(), frames: Vec::new(), noise: 0.002, voiced: 0, silent_run: 0, pause_frames }
    }

    fn push(&mut self, samples: &[f32]) -> Vec<Vec<f32>> {
        self.rest.extend_from_slice(samples);
        let whole = self.rest.len() / FRAME * FRAME;
        let ready: Vec<f32> = self.rest.drain(..whole).collect();
        ready.chunks_exact(FRAME).filter_map(|f| self.push_frame(f)).collect()
    }

    fn push_frame(&mut self, frame: &[f32]) -> Option<Vec<f32>> {
        let level = (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt();
        let voiced = level > (self.noise * 3.0).max(MIN_THRESHOLD);
        // Drop quickly to a quieter room, rise slowly so speech does not count as noise.
        self.noise = if level < self.noise {
            self.noise * 0.8 + level * 0.2
        } else {
            (self.noise * 1.003).min(level)
        }
        .max(1e-5);

        self.frames.push((level, frame.to_vec()));
        if voiced {
            self.voiced += 1;
            self.silent_run = 0;
        } else {
            self.silent_run += 1;
        }

        if self.voiced < MIN_VOICED_FRAMES {
            // Nothing worth sending yet. Keep only the lead-in once a sound has died down.
            if self.silent_run >= self.pause_frames || self.voiced == 0 {
                self.voiced = 0;
                let excess = self.frames.len().saturating_sub(PREROLL_FRAMES);
                self.frames.drain(..excess);
            }
            return None;
        }
        if self.silent_run >= self.pause_frames {
            return Some(self.take(self.frames.len()));
        }
        if self.frames.len() >= MAX_FRAMES {
            let from = self.frames.len() - CUT_SEARCH_FRAMES;
            let quietest = (from..self.frames.len())
                .min_by(|&a, &b| self.frames[a].0.total_cmp(&self.frames[b].0))?;
            return Some(self.take(quietest + 1));
        }
        None
    }

    /// Removes the first `count` frames as a phrase. The rest starts the next one.
    fn take(&mut self, count: usize) -> Vec<f32> {
        let phrase = self.frames.drain(..count).flat_map(|(_, f)| f).collect();
        let threshold = (self.noise * 3.0).max(MIN_THRESHOLD);
        self.voiced = self.frames.iter().filter(|(l, _)| *l > threshold).count();
        self.silent_run = 0;
        phrase
    }

    fn finish(&mut self) -> Option<Vec<f32>> {
        (self.voiced >= MIN_VOICED_FRAMES).then(|| self.take(self.frames.len()))
    }
}

/// Splits a finished recording at pauses.
pub fn split_phrases(samples: &[f32]) -> Vec<Vec<f32>> {
    let mut segmenter = Segmenter::new(PAUSE_FRAMES);
    let mut phrases = segmenter.push(samples);
    phrases.extend(segmenter.finish());
    phrases
}

/// Reads the settings and starts dictation.
pub fn start_from_settings(
    app: &AppHandle,
    store: &tauri_plugin_store::Store<tauri::Wry>,
    device: Option<&str>,
    model_id: String,
) -> Result<()> {
    let text = |key: &str| store.get(key).and_then(|v| v.as_str().map(String::from));
    let language = text("transcriptionLanguage").filter(|l| l != "auto");
    let corrections = match store.get("dictationCorrections") {
        Some(value) => serde_json::from_value(value).context("Invalid dictation corrections")?,
        None => Vec::new(),
    };
    // The filler list is English. "um" is a real word in Bosnian, for example.
    let remove_fillers = language.as_deref() == Some("en")
        && store.get("removeFillerWords").and_then(|v| v.as_bool()).unwrap_or(true);
    let filler_words = if remove_fillers {
        crate::commands::get_filler_words(app.clone())
    } else {
        Vec::new()
    };
    let auto_paste = text("pasteMode").as_deref() != Some("clipboard");
    let flag = |key: &str, default: bool| store.get(key).and_then(|v| v.as_bool()).unwrap_or(default);
    let save_history = flag("dictationSaveHistory", false) && flag("saveHistory", true);
    start(app, device, Config { model_id, language, corrections, filler_words, auto_paste, save_history })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: usize, amp: f32) -> Vec<f32> {
        (0..SAMPLE_RATE * ms / 1000).map(|i| amp * (i as f32 * 0.2).sin()).collect()
    }

    fn split(parts: &[(usize, f32)]) -> Vec<usize> {
        let audio: Vec<f32> = parts.iter().flat_map(|&(ms, amp)| tone(ms, amp)).collect();
        let mut s = Segmenter::new(PAUSE_FRAMES);
        // Uneven chunks, as an audio callback would deliver them.
        let mut out: Vec<Vec<f32>> = audio.chunks(777).flat_map(|c| s.push(c)).collect();
        out.extend(s.finish());
        out.iter().map(|p| p.len() * 1000 / SAMPLE_RATE).collect()
    }

    #[test]
    fn splits_at_long_pauses_only() {
        let q = 0.0005;
        assert_eq!(split(&[(1000, q), (2000, 0.1), (400, q), (1000, 0.1), (1500, q), (1000, 0.1), (300, q)]).len(), 2);
    }

    #[test]
    fn keeps_speech_from_a_quiet_microphone() {
        let q = 0.0001;
        let parts = split(&[(1000, q), (2000, 0.0015), (1000, q)]);
        assert_eq!(parts.len(), 1);
        assert!(parts[0] >= 2000, "{parts:?}");
    }

    #[test]
    fn ignores_silence_and_clicks() {
        assert!(split(&[(3000, 0.0005), (60, 0.3), (3000, 0.0005)]).is_empty());
        assert!(split(&[(5000, 0.0)]).is_empty());
    }

    #[test]
    fn cuts_long_speech_without_losing_audio() {
        // Syllables with short gaps, and no pause long enough to end a phrase.
        let speech: Vec<(usize, f32)> = (0..200).flat_map(|_| [(200, 0.1), (100, 0.0005)]).collect();
        let parts = split(&speech);
        assert!(parts.iter().all(|&ms| ms <= 24_000), "{parts:?}");
        assert!(parts.iter().sum::<usize>() >= 59_900, "{parts:?}");
    }

    #[test]
    fn commands_need_to_stand_alone() {
        assert_eq!(apply_commands("Novi red."), "\n");
        assert_eq!(apply_commands("Bez temperature. Novi red. Pluća uredna."), "Bez temperature.\nPluća uredna.");
        assert_eq!(apply_commands("Novi pasus"), "\n\n");
        assert_eq!(apply_commands("Dodan je novi red u tabeli."), "Dodan je novi red u tabeli.");
        assert_eq!(apply_commands("New line."), "\n");
    }

    #[test]
    fn spoken_punctuation_must_be_the_whole_phrase() {
        assert_eq!(spoken_punctuation("Tačka."), Some("."));
        assert_eq!(spoken_punctuation("bolna tačka"), None);
    }

    #[test]
    fn corrections_match_whole_words() {
        let c = vec![("amlo dipin".into(), "Amlodipin".into()), ("ekg".into(), "EKG".into())];
        assert_eq!(apply_corrections("Uveden amlo dipin, ekg uredan, ekgovi", &c), "Uveden Amlodipin, EKG uredan, ekgovi");
    }

    #[test]
    fn joins_phrases_with_single_spaces() {
        assert_eq!(join_phrase("", "Bol"), "Bol");
        assert_eq!(join_phrase("Bol.", "nema"), " Nema");
        assert_eq!(join_phrase("Bol", "nema"), " nema");
        assert_eq!(join_phrase("Bol", "."), ".");
        assert_eq!(join_phrase("Bol.\n", "Nema"), "Nema");
        assert_eq!(join_phrase("Bol", "\n"), "\n");
        assert_eq!(join_phrase("Bol", ""), "");
    }
}
