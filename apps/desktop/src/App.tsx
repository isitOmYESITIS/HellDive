import { Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import type { AgentMode, AppSettings, LocalSpeechModel, UiSnapshot, WindowKind } from "./shared/types";
import {
  INITIAL_MOCK_SNAPSHOT,
  clearDrawings,
  copyDiagnosticReport,
  getSnapshot,
  installSpeechModel,
  isTauriRuntime,
  openWindow,
  removeSpeechModel,
  replyConfirm,
  saveApiKey,
  setLiveMode,
  setMode,
  setOverlayInteractive,
  setTargetApp,
  stopActiveTask,
  subscribeSnapshot,
  submitTask,
  updateSettings,
} from "./shared/ipc";
import { PopoverView } from "./popover/PopoverView";
import { OnboardingView } from "./onboarding/OnboardingView";
import { SettingsView } from "./settings/SettingsView";
import { HistoryView } from "./history/HistoryView";
import { OverlayView } from "./overlay/OverlayView";
import { ConfirmPill } from "./confirm/ConfirmPill";
import { ShowcaseView } from "./preview/ShowcaseView";

function detectWindowKind(): WindowKind {
  const param = new URLSearchParams(window.location.search).get("window");
  if (
    param === "popover" ||
    param === "onboarding" ||
    param === "settings" ||
    param === "overlay" ||
    param === "confirm" ||
    param === "preview"
  ) {
    return param;
  }
  return isTauriRuntime() ? "popover" : "preview";
}

export default function App() {
  const kind = createMemo(() => detectWindowKind());
  const [snap, setSnap] = createSignal<UiSnapshot>(structuredClone(INITIAL_MOCK_SNAPSHOT));
  const [showHistoryInSettings, setShowHistoryInSettings] = createSignal(false);

  onMount(async () => {
    const k = kind();
    document.body.classList.toggle("hd-transparent", k === "overlay" || k === "confirm" || k === "popover");
    document.body.classList.toggle("hd-solid", k === "preview" || k === "onboarding" || k === "settings");

    if (isTauriRuntime()) {
      const initial = await getSnapshot();
      setSnap(initial);
      const unlisten = await subscribeSnapshot((next) => setSnap(next));
      onCleanup(() => unlisten());
    }
  });

  const patchSettings = (patch: Partial<AppSettings>) => {
    setSnap((prev) => ({
      ...prev,
      settings: { ...prev.settings, ...patch },
      liveDisabledReason:
        patch.sttMode === "on-device" || patch.sttMode === "whisper-local"
          ? "Live mode is disabled while voice stays on this PC."
          : patch.sttMode === "cloud" || patch.sttMode === "off"
            ? null
            : prev.liveDisabledReason,
    }));
    void updateSettings(patch);
  };

  const handleMode = (mode: AgentMode) => {
    setSnap((prev) => ({ ...prev, mode }));
    void setMode(mode);
  };

  const handleTarget = (exe: string | null) => {
    setSnap((prev) => ({
      ...prev,
      targetApp: exe,
      destinationLabel: exe
        ? `Private (${exe}) → ${prev.settings.provider}`
        : `Screen → ${prev.settings.provider}`,
    }));
    void setTargetApp(exe);
  };

  const handleLive = (on: boolean) => {
    setSnap((prev) => ({
      ...prev,
      liveOn: on,
      statusLabel: on ? "Live active" : "Ready",
      statusTone: on ? "active" : "ready",
    }));
    void setLiveMode(on);
  };

  const handleMic = () => {
    setSnap((prev) => ({
      ...prev,
      micActive: !prev.micActive,
      statusLabel: !prev.micActive ? "Listening" : "Ready",
      statusTone: !prev.micActive ? "active" : "ready",
    }));
  };

  const handleSubmit = (text: string, mode: AgentMode) => {
    setSnap((prev) => ({
      ...prev,
      statusLabel: "Working",
      statusTone: "active",
      activeTask: {
        id: `t_${Date.now()}`,
        title: text,
        elapsedLabel: "0:01",
        origin: "user",
        steps: [
          { id: "s1", label: `Heard "${text}"`, status: "done", elapsedLabel: "0.0 s" },
          { id: "s2", label: mode === "dry-run" ? "Planning dry run" : "Checking safety gate", status: "active" },
        ],
      },
    }));
    void submitTask(text, mode);
  };

  const handleStop = () => {
    setSnap((prev) => ({
      ...prev,
      activeTask: null,
      statusLabel: "Stopped",
      statusTone: "paused",
      micActive: false,
    }));
    void stopActiveTask();
  };

  const handleSaveKey = (provider: string, key: string) => {
    setSnap((prev) => ({
      ...prev,
      hasKeyForProvider: { ...prev.hasKeyForProvider, [provider]: true },
    }));
    void saveApiKey(provider, key);
  };

  const handleInstallSpeech = (id: LocalSpeechModel["id"]) => {
    setSnap((prev) => ({
      ...prev,
      speechModels: prev.speechModels.map((m) => (m.id === id ? { ...m, status: "installed" } : m)),
    }));
    void installSpeechModel(id);
  };

  const handleRemoveSpeech = (id: LocalSpeechModel["id"]) => {
    setSnap((prev) => ({
      ...prev,
      speechModels: prev.speechModels.map((m) => (m.id === id ? { ...m, status: "missing" } : m)),
    }));
    void removeSpeechModel(id);
  };

  const handleConfirm = (confirmId: string, approved: boolean) => {
    setSnap((prev) => ({
      ...prev,
      confirm: null,
      statusLabel: approved ? "Running" : "Cancelled",
      statusTone: approved ? "active" : "ready",
    }));
    void replyConfirm(confirmId, approved);
  };

  const handleClearDrawings = () => {
    setSnap((prev) => ({ ...prev, drawings: [] }));
    void clearDrawings();
  };

  const handleRestoreDrawings = () => {
    setSnap((prev) => ({ ...prev, drawings: structuredClone(INITIAL_MOCK_SNAPSHOT.drawings) }));
  };

  const handleDismissAnswer = () => {
    setSnap((prev) => ({ ...prev, answer: null, answerIsProblem: false }));
  };

  return (
    <>
      <Show when={kind() === "popover"}>
        <div class="p-0">
          <PopoverView
            snapshot={snap()}
            onSubmit={handleSubmit}
            onStop={handleStop}
            onModeChange={handleMode}
            onTargetChange={handleTarget}
            onToggleLive={handleLive}
            onToggleMic={handleMic}
            onOpenSettings={() => {
              setShowHistoryInSettings(false);
              void openWindow("settings");
            }}
            onOpenHistory={() => {
              setShowHistoryInSettings(true);
              void openWindow("settings");
            }}
            onDismissAnswer={handleDismissAnswer}
          />
        </div>
      </Show>

      <Show when={kind() === "onboarding"}>
        <div class="flex min-h-screen items-center justify-center bg-hd-void p-4">
          <OnboardingView
            snapshot={snap()}
            onSaveKey={handleSaveKey}
            onSelectProvider={(provider, model) => patchSettings({ provider, model })}
            onAcceptConsent={() => patchSettings({ consentAccepted: true })}
            onInstallSpeech={handleInstallSpeech}
            onComplete={() => {
              patchSettings({ onboardingComplete: true });
              void openWindow("popover");
            }}
          />
        </div>
      </Show>

      <Show when={kind() === "settings"}>
        <div class="flex min-h-screen items-center justify-center bg-hd-void p-4">
          <Show
            when={!showHistoryInSettings()}
            fallback={
              <HistoryView
                snapshot={snap()}
                onReplay={(item) => handleSubmit(item.title, "dry-run")}
              />
            }
          >
            <SettingsView
              snapshot={snap()}
              onUpdate={patchSettings}
              onModeChange={handleMode}
              onSaveKey={handleSaveKey}
              onInstallSpeech={handleInstallSpeech}
              onRemoveSpeech={handleRemoveSpeech}
              onCopyReport={() => void copyDiagnosticReport()}
              onRunOnboarding={() => void openWindow("onboarding")}
            />
          </Show>
        </div>
      </Show>

      <Show when={kind() === "overlay"}>
        <OverlayView
          companion={snap().companion}
          drawings={snap().drawings}
          onClearDrawings={handleClearDrawings}
          onStop={handleStop}
          onInteractiveChange={(v) => void setOverlayInteractive(v)}
        />
      </Show>

      <Show when={kind() === "confirm" && snap().confirm}>
        {(prompt) => (
          <div class="flex min-h-screen items-center justify-center p-2">
            <ConfirmPill prompt={prompt()} onReply={handleConfirm} />
          </div>
        )}
      </Show>

      <Show when={kind() === "preview"}>
        <ShowcaseView
          snapshot={snap()}
          onUpdateSettings={patchSettings}
          onModeChange={handleMode}
          onTargetChange={handleTarget}
          onToggleLive={handleLive}
          onToggleMic={handleMic}
          onSubmit={handleSubmit}
          onStop={handleStop}
          onSaveKey={handleSaveKey}
          onInstallSpeech={handleInstallSpeech}
          onRemoveSpeech={handleRemoveSpeech}
          onCopyReport={() => void copyDiagnosticReport()}
          onReplyConfirm={handleConfirm}
          onClearDrawings={handleClearDrawings}
          onRestoreDrawings={handleRestoreDrawings}
          onDismissAnswer={handleDismissAnswer}
        />
      </Show>
    </>
  );
}
