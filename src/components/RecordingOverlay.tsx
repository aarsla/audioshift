import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { LogicalPosition, LogicalSize } from "@tauri-apps/api/dpi";
import { availableMonitors, cursorPosition } from "@tauri-apps/api/window";
import { load } from "@tauri-apps/plugin-store";
import Waveform from "./Waveform";

function shortcutToDisplay(shortcut: string): string {
  if (navigator.userAgent.includes("Mac")) {
    return shortcut
      .replace("CmdOrCtrl", "\u2318")
      .replace("Cmd", "\u2318")
      .replace("Ctrl", "\u2303")
      .replace("Shift", "\u21E7")
      .replace("Alt", "\u2325")
      .replace("Space", "Space")
      .replace(/\+/g, " ");
  }
  return shortcut.replace(/\+/g, " + ");
}

export type OverlayTheme = "default" | "minimal" | "glass" | "compact";

type OverlayPosition =
  | "top-left" | "top-center" | "top-right"
  | "center-left" | "center" | "center-right"
  | "bottom-left" | "bottom-center" | "bottom-right";

const MARGIN = 20;

interface ThemeConfig {
  w: number;
  h: number;
  showWaveform: boolean;
  containerClass: string;
  waveformColor: string;
  /** Native CALayer corner radius (macOS). Matches CSS border-radius to avoid gap. */
  nativeRadius: number;
}

const IS_MAC = navigator.userAgent.includes("Mac");

const THEME_CONFIGS: Record<OverlayTheme, ThemeConfig> = {
  default: {
    w: 320, h: 96,
    showWaveform: true,
    containerClass: "bg-background/90 rounded-3xl",
    waveformColor: "",
    nativeRadius: 22, // rounded-3xl = --radius + 12px = 22px
  },
  minimal: {
    w: 320, h: 44,
    showWaveform: false,
    containerClass: "bg-background/90 rounded-full",
    waveformColor: "",
    nativeRadius: 22, // half of 44px height → pill
  },
  glass: {
    w: 320, h: 96,
    showWaveform: true,
    // Semi-transparent dark glass look. No backdrop-filter (kills canvas in WebKit).
    containerClass: "bg-zinc-900/75 border border-white/15 rounded-3xl",
    waveformColor: "255, 255, 255",
    nativeRadius: 22,
  },
  compact: {
    w: 110, h: 36,
    showWaveform: false,
    containerClass: "bg-background/90 rounded-xl",
    waveformColor: "",
    nativeRadius: 14, // rounded-xl = --radius + 4px = 14px
  },
};

interface WorkArea {
  x: number;
  y: number;
  width: number;
  height: number;
}

async function positionOverlay(
  win: ReturnType<typeof getCurrentWebviewWindow>,
  w: number,
  h: number,
) {
  const pos = (localStorage.getItem("overlayPosition") || "top-center") as OverlayPosition;
  try {
    await win.setSize(new LogicalSize(w, h));

    const workArea = await invoke<WorkArea | null>("get_work_area_at_cursor");

    let mx: number, my: number, mw: number, mh: number;

    if (workArea) {
      mx = workArea.x;
      my = workArea.y;
      mw = workArea.width;
      mh = workArea.height;
    } else {
      const cursor = await cursorPosition();
      const monitors = await availableMonitors();
      const monitor = monitors.find((m) => {
        const { x, y } = m.position;
        const { width, height } = m.size;
        return cursor.x >= x && cursor.x < x + width && cursor.y >= y && cursor.y < y + height;
      }) ?? monitors[0];

      if (!monitor) return;

      mx = monitor.position.x / monitor.scaleFactor;
      my = monitor.position.y / monitor.scaleFactor;
      mw = monitor.size.width / monitor.scaleFactor;
      mh = monitor.size.height / monitor.scaleFactor;
    }

    let x: number;
    let y: number;

    // Horizontal
    if (pos.includes("left")) {
      x = mx + MARGIN;
    } else if (pos.includes("right")) {
      x = mx + mw - w - MARGIN;
    } else {
      x = mx + (mw - w) / 2;
    }

    // Vertical
    if (pos.startsWith("top")) {
      y = my + MARGIN;
    } else if (pos.startsWith("bottom")) {
      y = my + mh - h - MARGIN;
    } else {
      y = my + (mh - h) / 2;
    }

    await win.setPosition(new LogicalPosition(x, y));
  } catch (e) {
    console.error("Failed to position overlay:", e);
  }
}

const ACCENT_RGB: Record<string, string> = {
  zinc:   "161, 161, 170",
  orange: "234, 136, 0",
  teal:   "0, 172, 172",
  green:  "0, 172, 105",
  blue:   "59, 130, 246",
  purple: "147, 81, 255",
  red:    "225, 72, 59",
};


function truncateMiddle(text: string, maxChars: number): string {
  const trimmed = text.replace(/\s+/g, " ").trim();
  if (trimmed.length <= maxChars) return trimmed;
  const ellipsis = " \u2026 ";
  const available = maxChars - ellipsis.length;
  const startLen = Math.ceil(available * 0.6);
  const endLen = available - startLen;
  return trimmed.slice(0, startLen).trimEnd() + ellipsis + trimmed.slice(-endLen).trimStart();
}

interface DictationState {
  active: boolean;
  /** Text is waiting because another window is active. */
  held: boolean;
  error: string | null;
}

interface Props {
  status: string;
  /** Why the last recording produced no text. */
  error: string | null;
  onErrorDismiss: () => void;
}

export default function RecordingOverlay({ status, error, onErrorDismiss }: Props) {
  const [amplitudes, setAmplitudes] = useState<number[]>([]);
  const [seconds, setSeconds] = useState(0);
  const timerRef = useRef<ReturnType<typeof setInterval> | null>(null);
  const [transcribedText, setTranscribedText] = useState<string | null>(null);
  const transcribedTextRef = useRef<string | null>(null);
  const autoHideTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [theme, setTheme] = useState<OverlayTheme>(
    () => (localStorage.getItem("overlayTheme") || "default") as OverlayTheme
  );
  const [accentKey, setAccentKey] = useState(() => localStorage.getItem("accentColor") || "orange");
  const isMac = navigator.userAgent.includes("Mac");
  const [hotkey, setHotkey] = useState(isMac ? "Alt+Space" : "Ctrl+Shift+Space");
  const [dismissDelay, setDismissDelay] = useState(() => {
    const stored = parseInt(localStorage.getItem("overlayDismissDelay") || "");
    return [-1, 0, 3, 5].includes(stored) ? stored : 3;
  });
  const [dictation, setDictation] = useState<DictationState>({ active: false, held: false, error: null });
  const [notice, setNotice] = useState<string | null>(null);
  const message = error ?? notice;

  useEffect(() => {
    const u1 = listen<DictationState>("dictation-changed", (event) => {
      setDictation(event.payload);
      // An error from the last phrases would vanish with the overlay, so keep it up.
      if (!event.payload.active && event.payload.error) setNotice(event.payload.error);
    });
    const u2 = listen<string>("dictation-error", (event) => setNotice(event.payload));
    return () => { u1.then((fn) => fn()); u2.then((fn) => fn()); };
  }, []);

  useEffect(() => {
    if (status === "recording") setNotice(null);
  }, [status]);

  // Sync settings cross-window via tauri store onKeyChange
  useEffect(() => {
    let cleanups: (() => void)[] = [];
    invoke<string>("get_current_hotkey").then(setHotkey).catch(() => {});
    load("settings.json").then(async (store) => {
      // Read initial values (onKeyChange only fires on subsequent changes)
      const savedAccent = await store.get<string>("accentColor");
      if (savedAccent) setAccentKey(savedAccent);
      const savedTheme = await store.get<string>("overlayTheme");
      if (savedTheme) setTheme(savedTheme as OverlayTheme);
      const savedDelay = await store.get<number>("overlayDismissDelay");
      if (savedDelay != null) setDismissDelay(savedDelay);

      const u1 = await store.onKeyChange<string>("overlayTheme", (v) => {
        if (v) setTheme(v as OverlayTheme);
      });
      const u2 = await store.onKeyChange<string>("accentColor", (v) => {
        if (v) setAccentKey(v);
      });
      const u3 = await store.onKeyChange<string>("themeMode", (v) => {
        const root = document.documentElement;
        if (v === "dark") root.classList.add("dark");
        else if (v === "light") root.classList.remove("dark");
        else root.classList.toggle("dark", window.matchMedia("(prefers-color-scheme: dark)").matches);
      });
      const u4 = await store.onKeyChange<string>("hotkey", (v) => {
        if (v) setHotkey(v);
      });
      const u5 = await store.onKeyChange<number>("overlayDismissDelay", (v) => {
        if (v != null) setDismissDelay(v);
      });
      cleanups = [u1, u2, u3, u4, u5];
    });
    return () => { cleanups.forEach((fn) => fn()); };
  }, []);

  const config = THEME_CONFIGS[theme];
  const waveformColor = config.waveformColor || (ACCENT_RGB[accentKey] || ACCENT_RGB.blue);

  // Transparent body so backdrop-blur (glass) can see through to desktop.
  // CALayer mask radius matches CSS radius exactly — no gap visible.
  useEffect(() => {
    document.documentElement.style.overflow = "hidden";
    document.body.style.overflow = "hidden";
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";
  }, []);

  useEffect(() => {
    const win = getCurrentWebviewWindow();

    if (status === "recording") {
      invoke("stop_overlay_dismiss_monitor").catch(() => {});
      const setup = IS_MAC
        ? invoke("set_overlay_corner_radius", { radius: config.nativeRadius })
        : Promise.resolve();
      setup.then(() => positionOverlay(win, config.w, config.h)).then(() => win.show());
      setSeconds(0);
      setAmplitudes([]);
      transcribedTextRef.current = null;
      setTranscribedText(null);
      if (autoHideTimerRef.current) { clearTimeout(autoHideTimerRef.current); autoHideTimerRef.current = null; }
      timerRef.current = setInterval(() => setSeconds((s) => s + 1), 1000);
    } else if (status === "transcribing") {
      // Keep visible but stop timer
      if (timerRef.current) clearInterval(timerRef.current);
    } else {
      if (timerRef.current) clearInterval(timerRef.current);
      setSeconds(0);
      setAmplitudes([]);

      const hasText = transcribedTextRef.current;
      const showText = hasText && dismissDelay !== 0 && (theme === "default" || theme === "glass");
      if (showText && dismissDelay > 0) {
        // Auto-hide after delay, Esc to dismiss early
        invoke("start_overlay_dismiss_monitor").catch(() => {});
        autoHideTimerRef.current = setTimeout(() => {
          invoke("stop_overlay_dismiss_monitor").catch(() => {});
          transcribedTextRef.current = null;
          setTranscribedText(null);
          win.hide();
        }, dismissDelay * 1000);
      } else if (showText && dismissDelay === -1) {
        // Keep visible until next recording or Esc
        invoke("start_overlay_dismiss_monitor").catch(() => {});
      } else {
        transcribedTextRef.current = null;
        setTranscribedText(null);
        win.hide();
      }
    }

    return () => {
      if (timerRef.current) clearInterval(timerRef.current);
      if (autoHideTimerRef.current) { clearTimeout(autoHideTimerRef.current); autoHideTimerRef.current = null; }
    };
  }, [status, theme, dismissDelay]);

  useEffect(() => {
    const unlisten = listen<number>("audio-amplitude", (event) => {
      setAmplitudes((prev) => {
        const next = [...prev, event.payload];
        return next.length > 60 ? next.slice(-60) : next;
      });
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    const unlisten = listen<string>("transcription-complete", (event) => {
      if (event.payload) {
        transcribedTextRef.current = event.payload;
        setTranscribedText(event.payload);
      }
    });
    return () => { unlisten.then((fn) => fn()); };
  }, []);

  useEffect(() => {
    const win = getCurrentWebviewWindow();
    const unlisten = listen("overlay-dismiss", () => {
      if (autoHideTimerRef.current) { clearTimeout(autoHideTimerRef.current); autoHideTimerRef.current = null; }
      transcribedTextRef.current = null;
      setTranscribedText(null);
      win.hide();
    });
    return () => { unlisten.then((fn) => fn()); };
  }, []);

  // Declared after the status effect, which hides the window when recording ends.
  useEffect(() => {
    if (!message || status !== "idle") return;
    const win = getCurrentWebviewWindow();
    const { w, h, nativeRadius } = THEME_CONFIGS.default;
    const setup = IS_MAC ? invoke("set_overlay_corner_radius", { radius: nativeRadius }) : Promise.resolve();
    setup.then(() => positionOverlay(win, w, h)).then(() => win.show());
    const timer = setTimeout(() => {
      win.hide();
      setNotice(null);
      onErrorDismiss();
    }, 6000);
    return () => clearTimeout(timer);
  }, [message, status]);

  const formatTime = (s: number) => {
    const m = Math.floor(s / 60);
    const sec = s % 60;
    return `${m}:${sec.toString().padStart(2, "0")}`;
  };

  if (message && status === "idle") {
    return (
      <div
        className="flex items-center justify-center h-full px-4 select-none bg-background/90 rounded-3xl"
        data-tauri-drag-region
      >
        <p className="text-xs leading-relaxed text-center line-clamp-3 text-destructive">{message}</p>
      </div>
    );
  }

  const dotClass = dictation.held || dictation.error ? "bg-amber-500" : "bg-red-500";
  const hint = !dictation.active
    ? `${shortcutToDisplay(hotkey)} to finish · Esc to cancel`
    : dictation.error
      ? dictation.error
      : dictation.held
        ? "Return to your document to insert"
        : `${shortcutToDisplay(hotkey)} to finish`;

  if (transcribedText && (theme === "default" || theme === "glass") && status === "idle") {
    const isGlass = theme === "glass";
    return (
      <div
        className={`flex flex-col h-full px-4 py-3 select-none ${config.containerClass}`}
        data-tauri-drag-region
      >
        <div className="flex-1 min-h-0 flex items-center justify-center overflow-hidden">
          <p className={`text-xs leading-relaxed text-center line-clamp-3 ${isGlass ? "text-white/90" : "text-foreground"}`}>
            {truncateMiddle(transcribedText, 90)}
          </p>
        </div>
        <div className={`flex items-center justify-center text-xs ${isGlass ? "text-white/50" : "text-muted-foreground"}`}>
          <span className="text-[11px]">
            Copied to clipboard{dismissDelay !== 0 ? " · Esc to dismiss" : ""}
          </span>
        </div>
      </div>
    );
  }

  if (status === "transcribing") {
    const isSmall = theme === "compact" || theme === "minimal";
    const isGlass = theme === "glass";
    const dotRgb = isGlass ? waveformColor : (ACCENT_RGB[accentKey] || ACCENT_RGB.orange);
    const dotSize = isSmall ? "w-1.5 h-1.5" : "w-2 h-2";
    return (
      <div
        className={`flex items-center justify-center h-full px-4 select-none ${config.containerClass}`}
        data-tauri-drag-region
      >
        <div className={`flex flex-col items-center gap-1.5 ${isGlass ? "text-white/80" : "text-foreground"} ${isSmall ? "text-xs" : "text-sm"}`}>
          <div className="flex items-center gap-1">
            {[0, 1, 2].map((i) => (
              <div
                key={i}
                className={`${dotSize} rounded-full`}
                style={{
                  backgroundColor: `rgb(${dotRgb})`,
                  animation: "transcribe-bounce 0.6s ease-in-out infinite alternate",
                  animationDelay: `${i * 0.15}s`,
                }}
              />
            ))}
          </div>
          {!isSmall && <span className="text-muted-foreground text-[11px]">Transcribing</span>}
        </div>
      </div>
    );
  }

  // Compact: red dot + timer only, no buttons
  if (theme === "compact") {
    return (
      <div
        className={`flex items-center justify-center gap-2 h-full px-4 select-none ${config.containerClass}`}
        data-tauri-drag-region
      >
        <span className={`w-2 h-2 rounded-full ${dotClass} animate-pulse`} />
        <span className="text-foreground font-mono text-xs">{formatTime(seconds)}</span>
      </div>
    );
  }

  // Minimal: red dot + timer + mini waveform + hotkey hint, pill shape
  if (theme === "minimal") {
    return (
      <div
        className={`flex items-center h-full px-4 gap-3 select-none ${config.containerClass}`}
        data-tauri-drag-region
      >
        <div className="flex items-center gap-2 shrink-0">
          <span className={`w-2 h-2 rounded-full ${dotClass} animate-pulse`} />
          <span className="text-foreground font-mono text-xs">{formatTime(seconds)}</span>
        </div>
        <div className="flex-1 min-w-0 h-5 flex items-center">
          <Waveform amplitudes={amplitudes} barColor={waveformColor} />
        </div>
        <span className="text-muted-foreground text-[10px] shrink-0">
          {hint}
        </span>
      </div>
    );
  }

  // Default / Glass: full layout with waveform + timer + hotkey hints
  // Glass uses native NSVisualEffectView for blur — no CSS backdrop-filter needed.
  return (
    <div
      className={`flex flex-col h-full px-4 py-3 select-none ${config.containerClass}`}
      data-tauri-drag-region
    >
      <div className="flex-1 min-h-0 flex items-center overflow-hidden">
        <Waveform amplitudes={amplitudes} barColor={waveformColor} />
      </div>
      <div className="flex items-center justify-between text-xs text-muted-foreground">
        <div className="flex items-center gap-2">
          <span className={`w-2 h-2 rounded-full ${dotClass} animate-pulse`} />
          <span className="text-foreground font-mono">{formatTime(seconds)}</span>
        </div>
        <span className="text-[11px]">
          {hint}
        </span>
      </div>
    </div>
  );
}
