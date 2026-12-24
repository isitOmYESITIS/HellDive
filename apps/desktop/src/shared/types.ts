/** Mirrors crates/protocol/src/session.rs + UI state contracts. */

export type CaptureScope = "screen" | "app";
export type AgentMode = "dry-run" | "background" | "drive" | "guide";
export type WindowKind = "popover" | "onboarding" | "settings" | "overlay" | "confirm" | "preview";

export type CompanionState =
  | "idle"
  | "listening"
  | "thinking"
  | "working"
  | "paused"
  | "error"
  | "done";

export interface DisplayInfo {
  id: number;
  width_pt: number;
  height_pt: number;
  scale: number;
  origin: [number, number];
}

export interface SessionCreate {
  client?: string;
  capture: CaptureScope;
  mode: AgentMode;
  modes?: AgentMode[];
  displays?: DisplayInfo[];
  input_backend?: string;
  target_app?: string;
  capabilities?: string[];
  confirmations?: boolean;
  app_notes?: boolean;
  drive_consent?: boolean;
  platform?: "windows";
  owner_nonce?: string;
  owner_proof?: string;
}

export interface SessionCreated {
  session: string;
  brain: string;
  provider?: string;
  decider?: string;
  stt?: string;
  routines: boolean;
  voice_local: boolean;
  owner_proof?: string;
}

export interface TargetWindow {
  pid: number;
  exe: string;
  title: string;
  elevated?: boolean;
  blockedReason?: string;
}

export type TaskStepStatus = "done" | "active" | "pending" | "error";

export interface TaskStep {
  id: string;
  label: string;
  status: TaskStepStatus;
  elapsedLabel?: string;
  countdownS?: number;
}

export interface ActiveTask {
  id: string;
  title: string;
  elapsedLabel: string;
  steps: TaskStep[];
  origin: "user" | "model";
}

export interface HistoryItem {
  id: string;
  title: string;
  mode: AgentMode;
  status: "done" | "stopped" | "failed";
  origin: "user" | "model";
  durationLabel: string;
  stepsCount: number;
  timestampLabel: string;
  summary: string;
  canSaveRoutine: boolean;
}

export interface ConfirmPrompt {
  confirmId: string;
  summary: string;
  detail?: string;
  countdownS: number;
  totalS: number;
  alwaysAsk: boolean;
  riskTag: "send" | "delete" | "payment" | "credentials" | "signature" | "close" | "system";
}

export type DrawPrimitiveKind =
  | "box"
  | "circle"
  | "ellipse"
  | "line"
  | "arrow"
  | "stroke"
  | "step"
  | "label"
  | "card"
  | "text"
  | "pen"
  | "marker"
  | "answer";

export interface DrawItem {
  id: string;
  kind: DrawPrimitiveKind;
  color: string;
  keep?: boolean;
  width?: number;
  x?: number;
  y?: number;
  w?: number;
  h?: number;
  r?: number;
  x1?: number;
  y1?: number;
  x2?: number;
  y2?: number;
  points?: Array<[number, number]>;
  step?: number;
  text?: string;
}

export interface CompanionSnapshot {
  state: CompanionState;
  x: number;
  y: number;
  label: string;
  micLevel: number; // 0..1
  trail: Array<[number, number]>;
  speculativeTarget?: { x: number; y: number } | null;
}

export interface ProviderOption {
  id: string;
  name: string;
  defaultModel: string;
  requiresKey: boolean;
  keyEnvName?: string;
  description: string;
  hint?: string;
  isLocal?: boolean;
}

export interface LocalSpeechModel {
  id: "parakeet:v3" | "canary:180m-flash" | "whisper:small" | "whisper:turbo";
  name: string;
  sizeLabel: string;
  languages: string;
  status: "installed" | "missing" | "downloading";
  progress?: number;
  recommended?: boolean;
}

export interface AppNoteEntry {
  app: string;
  notes: string[];
}

export interface ReadinessCheck {
  id: string;
  label: string;
  status: "ok" | "warn" | "error";
  detail: string;
}

export interface AppSettings {
  provider: string;
  model: string;
  decider: string;
  liveProvider: string;
  grounder: string;
  ollamaUrl: string;
  ollamaThink: boolean;
  dexterUrl: string;
  sttMode: "cloud" | "whisper-local" | "on-device" | "off";
  localSpeechModel: LocalSpeechModel["id"];
  sttLanguage: string;
  sttEarly: "auto" | "on" | "off";
  speakReplies: boolean;
  ttsBackend: "windows-offline" | "openai";
  captureScope: CaptureScope;
  hidePasswordManagers: boolean;
  excludedApps: string[];
  appNotesEnabled: boolean;
  memoryEnabled: boolean;
  driveAllowed: boolean;
  confirmations: boolean;
  pointerTolerance: "normal" | "assistive";
  pttShortcut: string;
  wsServerEnabled: boolean;
  wsPort: number;
  autostart: boolean;
  logSessions: boolean;
  autoUpdateCheck: boolean;
  drawVisible: boolean;
  consentAccepted: boolean;
  onboardingComplete: boolean;
}

export interface UiSnapshot {
  statusLabel: string;
  statusTone: "ready" | "active" | "waiting" | "paused" | "error";
  destinationLabel: string;
  mode: AgentMode;
  targetApp: string | null;
  liveOn: boolean;
  liveDisabledReason: string | null;
  micActive: boolean;
  micLevel: number;
  activeTask: ActiveTask | null;
  windows: TargetWindow[];
  history: HistoryItem[];
  settings: AppSettings;
  hasKeyForProvider: Record<string, boolean>;
  speechModels: LocalSpeechModel[];
  appNotes: AppNoteEntry[];
  readiness: ReadinessCheck[];
  companion: CompanionSnapshot;
  drawings: DrawItem[];
  confirm: ConfirmPrompt | null;
}
