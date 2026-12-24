import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AgentMode,
  AppSettings,
  LocalSpeechModel,
  ProviderOption,
  UiSnapshot,
  WindowKind,
} from "./types";

/** Detects whether the app is running inside Tauri v2 WebView2 vs browser preview. */
export const isTauriRuntime = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const PROVIDER_CATALOG: ProviderOption[] = [
  {
    id: "demo",
    name: "Demo",
    defaultModel: "demo",
    requiresKey: false,
    description: "Scripted offline model for a safe first look: no key, no network.",
  },
  {
    id: "openrouter",
    name: "OpenRouter",
    defaultModel: "anthropic/claude-haiku-5.5",
    requiresKey: true,
    keyEnvName: "OPENROUTER_API_KEY",
    description: "One key reaches Claude, GPT, Gemini, Qwen, and DeepSeek models.",
  },
  {
    id: "openai",
    name: "OpenAI",
    defaultModel: "gpt-6-luna",
    requiresKey: true,
    keyEnvName: "OPENAI_API_KEY",
    description: "OpenAI Responses API with streamed line-by-line commands.",
  },
  {
    id: "anthropic",
    name: "Anthropic",
    defaultModel: "claude-haiku-5.5",
    requiresKey: true,
    keyEnvName: "ANTHROPIC_API_KEY",
    description: "Direct Anthropic Messages API with low-latency vision planning.",
  },
  {
    id: "gemini",
    name: "Google Gemini",
    defaultModel: "gemini-3.1-flash-lite",
    requiresKey: true,
    keyEnvName: "GEMINI_API_KEY",
    description: "Gemini streaming + native Computer Use and Live voice support.",
  },
  {
    id: "deepseek",
    name: "DeepSeek",
    defaultModel: "deepseek-flash",
    requiresKey: true,
    keyEnvName: "DEEPSEEK_API_KEY",
    description: "Fast vision-capable DeepSeek Chat Completions.",
  },
  {
    id: "ollama",
    name: "Local (Ollama)",
    defaultModel: "qwen3-vl:4b",
    requiresKey: false,
    isLocal: true,
    description: "100% on your PC. Zero screen frames or text leave this machine.",
    hint: "ollama pull qwen3-vl:4b",
  },
  {
    id: "chatgpt",
    name: "ChatGPT Plan (Codex CLI)",
    defaultModel: "default",
    requiresKey: false,
    description: "Use your signed-in Codex CLI with no separate API key.",
    hint: "codex login",
  },
];

export const INITIAL_MOCK_SNAPSHOT: UiSnapshot = {
  statusLabel: "Waiting for you",
  statusTone: "waiting",
  destinationLabel: "Screen → OpenRouter (Claude)",
  mode: "background",
  targetApp: "Notepad.exe",
  liveOn: false,
  liveDisabledReason: null,
  micActive: false,
  micLevel: 0.42,
  windows: [
    { pid: 4120, exe: "Notepad.exe", title: "release-notes.txt — Notepad" },
    { pid: 8824, exe: "chrome.exe", title: "HellDive — GitHub" },
    { pid: 1928, exe: "Code.exe", title: "session.rs — HellDive" },
    {
      pid: 6044,
      exe: "WindowsTerminal.exe",
      title: "PowerShell",
      blockedReason: "Multi-program terminal tabs cannot be isolated safely in Private mode.",
    },
    { pid: 5510, exe: "Taskmgr.exe", title: "Task Manager", elevated: true },
  ],
  activeTask: {
    id: "t_42",
    title: "Search for quarterly report",
    elapsedLabel: "0:08",
    origin: "user",
    steps: [
      { id: "s1", label: 'Heard "search for quarterly report"', status: "done", elapsedLabel: "0.7 s" },
      { id: "s2", label: "Focused search field (#4)", status: "done", elapsedLabel: "0.9 s" },
      { id: "s3", label: 'Typed "quarterly report"', status: "done", elapsedLabel: "0.6 s" },
      { id: "s4", label: "Press Search", status: "active", countdownS: 3 },
      { id: "s5", label: "Verify results list", status: "pending" },
    ],
  },
  history: [
    {
      id: "h1",
      title: "Search for quarterly report",
      mode: "background",
      status: "done",
      origin: "user",
      durationLabel: "3.4 s",
      stepsCount: 4,
      timestampLabel: "Today, 2:41 PM",
      summary: "Found 3 matching documents in File Explorer.",
      canSaveRoutine: true,
    },
    {
      id: "h2",
      title: "Guide me to export CSV in Excel",
      mode: "guide",
      status: "done",
      origin: "user",
      durationLabel: "1.9 s",
      stepsCount: 2,
      timestampLabel: "Today, 1:18 PM",
      summary: "Highlighted File → Save As and circled format dropdown.",
      canSaveRoutine: false,
    },
    {
      id: "h3",
      title: "Sign in to portal ([typed 14 chars: password])",
      mode: "drive",
      status: "stopped",
      origin: "user",
      durationLabel: "5.2 s",
      stepsCount: 2,
      timestampLabel: "Yesterday",
      summary: "Stopped by Esc×2 before submitting credentials.",
      canSaveRoutine: false,
    },
    {
      id: "h4",
      title: "Close unused browser tabs",
      mode: "background",
      status: "failed",
      origin: "model",
      durationLabel: "2.1 s",
      stepsCount: 1,
      timestampLabel: "Yesterday",
      summary: "Refused Ctrl+W confirmation timeout (60 s).",
      canSaveRoutine: false,
    },
  ],
  settings: {
    provider: "openrouter",
    model: "anthropic/claude-haiku-5.5",
    decider: "openai:gpt-6-luna",
    liveProvider: "gemini-live:gemini-live-1",
    grounder: "gemini-computer-use:gemini-3.5-flash-lite",
    ollamaUrl: "http://127.0.0.1:11434/v1",
    ollamaThink: false,
    dexterUrl: "",
    sttMode: "cloud",
    localSpeechModel: "parakeet:v3",
    sttLanguage: "",
    sttEarly: "auto",
    speakReplies: false,
    ttsBackend: "windows-offline",
    captureScope: "screen",
    hidePasswordManagers: true,
    excludedApps: ["KeePassXC.exe", "Bitwarden.exe"],
    appNotesEnabled: true,
    memoryEnabled: true,
    driveAllowed: false,
    confirmations: true,
    pointerTolerance: "normal",
    pttShortcut: "Ctrl+Space",
    wsServerEnabled: false,
    wsPort: 8765,
    autostart: false,
    logSessions: false,
    autoUpdateCheck: false,
    drawVisible: false,
    consentAccepted: false,
    onboardingComplete: false,
  },
  hasKeyForProvider: {
    demo: true,
    openrouter: true,
    openai: false,
    anthropic: false,
    gemini: false,
    deepseek: false,
    ollama: true,
    chatgpt: true,
  },
  speechModels: [
    {
      id: "parakeet:v3",
      name: "Parakeet v3",
      sizeLabel: "670 MB",
      languages: "25 European languages",
      status: "missing",
      recommended: true,
    },
    {
      id: "canary:180m-flash",
      name: "Canary 180M Flash",
      sizeLabel: "580 MB",
      languages: "English, French, German, Spanish",
      status: "installed",
    },
    {
      id: "whisper:small",
      name: "Whisper Small",
      sizeLabel: "250 MB",
      languages: "99 languages",
      status: "missing",
    },
    {
      id: "whisper:turbo",
      name: "Whisper Turbo",
      sizeLabel: "1.1 GB",
      languages: "99 languages (GPU recommended)",
      status: "missing",
    },
  ],
  appNotes: [
    { app: "OUTLOOK.EXE", notes: ["Sign emails with 'Best, Om'."] },
    { app: "Code.exe", notes: ["Prefer running targeted tests before full suite."] },
  ],
  readiness: [
    { id: "capture", label: "Windows.Graphics.Capture", status: "ok", detail: "Monitor & Private window capture ready." },
    { id: "webview2", label: "WebView2 Runtime", status: "ok", detail: "Evergreen runtime detected (Windows 11)." },
    { id: "hooks", label: "Kill switch & PTT hooks", status: "ok", detail: "Esc×2 and Ctrl+Space low-level hook ready." },
    { id: "mic", label: "Microphone (WASAPI)", status: "ok", detail: "Default 48 kHz mono input available." },
    {
      id: "uipi",
      label: "Elevated windows (UIPI)",
      status: "warn",
      detail: "Running non-elevated. Admin windows cannot be controlled until you click a normal window.",
    },
  ],
  companion: {
    state: "working",
    x: 420,
    y: 230,
    label: "Working",
    micLevel: 0.65,
    trail: [
      [180, 140],
      [235, 165],
      [295, 190],
      [355, 210],
      [420, 230],
    ],
    speculativeTarget: { x: 560, y: 215 },
  },
  drawings: [
    { id: "d1", kind: "box", color: "#34d399", x: 110, y: 80, w: 220, h: 48, text: "Search Field", keep: true },
    { id: "d2", kind: "step", color: "#4ade80", x: 96, y: 80, step: 1, keep: true },
    { id: "d3", kind: "arrow", color: "#6ee7b7", x1: 340, y1: 104, x2: 490, y2: 145, text: "Click Export" },
    { id: "d4", kind: "circle", color: "#22c55e", x: 520, y: 165, r: 34 },
    {
      id: "d5",
      kind: "card",
      color: "#10b981",
      x: 110,
      y: 175,
      w: 250,
      text: "Guide mode explains without clicking.\nPress Esc anytime to clear ink.",
      keep: true,
    },
    {
      id: "d6",
      kind: "marker",
      color: "#4ade80",
      points: [
        [430, 250],
        [490, 246],
        [565, 252],
        [635, 248],
      ],
      width: 14,
    },
    {
      id: "d7",
      kind: "answer",
      color: "#34d399",
      x: 390,
      y: 280,
      w: 290,
      text: "Found **3 matching files**.\nThe newest is `Q4-summary.pdf` modified today at 2:14 PM.",
    },
  ],
  confirm: {
    confirmId: "c_01",
    summary: 'Press "Send" in Slack',
    detail: "This sends a message you cannot undo.",
    countdownS: 30,
    totalS: 60,
    alwaysAsk: true,
    riskTag: "send",
  },
};

export async function getSnapshot(): Promise<UiSnapshot> {
  if (!isTauriRuntime()) return structuredClone(INITIAL_MOCK_SNAPSHOT);
  return invoke<UiSnapshot>("get_snapshot");
}

export async function submitTask(text: string, mode: AgentMode): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("submit_task", { text, mode });
}

export async function stopActiveTask(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("stop_active_task");
}

export async function setMode(mode: AgentMode): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("set_mode", { mode });
}

export async function setTargetApp(exe: string | null): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("set_target_app", { exe });
}

export async function setLiveMode(on: boolean): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("set_live_mode", { on });
}

export async function updateSettings(patch: Partial<AppSettings>): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("update_settings", { patch });
}

/** Write-only API key setter — saves directly into Windows Credential Manager. Never read back! */
export async function saveApiKey(provider: string, key: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("save_api_key", { provider, key });
}

export async function replyConfirm(confirmId: string, approved: boolean): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("reply_confirm", { confirmId, approved });
}

export async function openWindow(kind: Exclude<WindowKind, "preview">): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("open_window", { kind });
}

export async function setOverlayInteractive(interactive: boolean): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("set_overlay_interactive", { interactive });
}

export async function clearDrawings(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("clear_drawings");
}

export async function installSpeechModel(id: LocalSpeechModel["id"]): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("install_speech_model", { id });
}

export async function removeSpeechModel(id: LocalSpeechModel["id"]): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("remove_speech_model", { id });
}

export async function copyDiagnosticReport(): Promise<string> {
  const fallback = JSON.stringify(
    {
      app: "HellDive/0.1.0",
      platform: "windows-x86_64",
      keys: "redacted",
      typedText: "redacted",
      telemetry: "none",
    },
    null,
    2,
  );
  if (!isTauriRuntime()) {
    await navigator.clipboard?.writeText(fallback).catch(() => {});
    return fallback;
  }
  return invoke<string>("copy_diagnostic_report");
}

export async function subscribeSnapshot(cb: (snap: UiSnapshot) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<UiSnapshot>("helldive://snapshot", (event) => cb(event.payload));
}
