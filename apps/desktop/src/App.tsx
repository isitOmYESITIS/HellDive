import { Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import type { AgentMode, AppSettings, LocalSpeechModel, UiSnapshot, WindowKind } from "./shared/types";
import {
  INITIAL_MOCK_SNAPSHOT,
  clearDrawings,
  copyDiagnosticReport,
  deleteApiKey,
  dragPopoverDot,
  getSnapshot,
  installSpeechModel,
  isTauriRuntime,
  hideWindow,
  openWindow,
  removeSpeechModel,
  replyConfirm,
  saveApiKey,
  setLiveMode,
  setMode,
  setOverlayInteractive,
  setPopoverBounds,
  setTargetApp,
  stopActiveTask,
  subscribeHookEvent,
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
import { FloatingDotShell } from "./dot/FloatingDotShell";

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

const SETTINGS_VIEW_KEY = "hd-settings-view-request";

function readRequestedSettingsView(): "settings" | "history" | null {
  try {
    const raw = window.localStorage.getItem(SETTINGS_VIEW_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as { view?: unknown };
    if (parsed.view === "history" || parsed.view === "settings") {
      return parsed.view;
    }
  } catch {
    // Ignore storage errors in restricted webviews.
  }
  return null;
}

function requestSettingsWindow(view: "settings" | "history"): void {
  try {
    window.localStorage.setItem(SETTINGS_VIEW_KEY, JSON.stringify({ view, ts: Date.now() }));
  } catch {
    // Ignore storage errors.
  }
  void openWindow("settings");
}

export default function App() {
  const kind = createMemo(() => detectWindowKind());
  const [snap, setSnap] = createSignal<UiSnapshot>(structuredClone(INITIAL_MOCK_SNAPSHOT));
  const [showHistoryInSettings, setShowHistoryInSettings] = createSignal(
    readRequestedSettingsView() === "history",
  );

  onMount(() => {
    const k = kind();
    document.body.classList.toggle("hd-transparent", k === "overlay" || k === "confirm" || k === "popover");
    document.body.classList.toggle("hd-solid", k === "preview" || k === "onboarding" || k === "settings");

    if (k === "settings") {
      const onStorage = (e: StorageEvent) => {
        if (e.key !== SETTINGS_VIEW_KEY) return;
        const next = readRequestedSettingsView();
        if (next) setShowHistoryInSettings(next === "history");
      };
      window.addEventListener("storage", onStorage);
      onCleanup(() => window.removeEventListener("storage", onStorage));
    }

    if (!isTauriRuntime()) return;

    let disposed = false;
    let unlistenSnap: (() => void) | undefined;
    let unlistenHook: (() => void) | undefined;

    onCleanup(() => {
      disposed = true;
      unlistenSnap?.();
      unlistenHook?.();
    });

    void (async () => {
      const initial = await getSnapshot();
      if (disposed) return;
      setSnap(initial);
      if (k === "popover") {
        const useDot = initial.settings.showFloatingDot ?? true;
        await setPopoverBounds(
          useDot,
          initial.settings.dotX ?? 0.96,
          initial.settings.dotY ?? 0.78,
        ).catch(() => {});
      }
      if (disposed) return;
      const snapCb = await subscribeSnapshot((next) => setSnap(next));
      if (disposed) {
        snapCb();
        return;
      }
      unlistenSnap = snapCb;

      const hookCb = await subscribeHookEvent((ev) => {
        if (ev.kind === "ptt-pressed") {
          setSnap((prev) => ({
            ...prev,
            micActive: true,
            statusLabel: "Listening",
            statusTone: "active",
          }));
        } else if (ev.kind === "ptt-released") {
          setSnap((prev) => ({
            ...prev,
            micActive: false,
            statusLabel: prev.statusLabel === "Listening" ? "Ready" : prev.statusLabel,
            statusTone: prev.statusLabel === "Listening" ? "ready" : prev.statusTone,
          }));
        } else if (ev.kind === "emergency-stop") {
          setSnap((prev) => ({
            ...prev,
            activeTask: null,
            micActive: false,
            statusLabel: "Stopped",
            statusTone: "paused",
          }));
          void refreshFromBackend();
        } else if (ev.kind === "hook-failed") {
          setSnap((prev) => ({
            ...prev,
            activeTask: null,
            micActive: false,
            statusLabel: "Stopped",
            statusTone: "error",
            answer: `Global hook failed: ${ev.message}`,
            answerIsProblem: true,
          }));
          void refreshFromBackend();
        } else if (ev.kind === "user-takeover") {
          void refreshFromBackend();
        }
      });
      if (disposed) {
        hookCb();
        return;
      }
      unlistenHook = hookCb;
    })();
  });

  const reportError = (err: unknown) => {
    const message = err instanceof Error ? err.message : String(err);
    setSnap((prev) => ({
      ...prev,
      statusLabel: "Error",
      statusTone: "error",
      answer: message,
      answerIsProblem: true,
    }));
  };

  const refreshFromBackend = async () => {
    if (!isTauriRuntime()) return;
    try {
      setSnap(await getSnapshot());
    } catch (err) {
      reportError(err);
    }
  };

  const patchSettings = (patch: Partial<AppSettings>) => {
    if (!isTauriRuntime()) {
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
      return;
    }
    void updateSettings(patch)
      .then(() => refreshFromBackend())
      .catch(reportError);
  };

  const handleMode = (mode: AgentMode) => {
    if (!isTauriRuntime()) {
      setSnap((prev) => ({ ...prev, mode }));
      return;
    }
    void setMode(mode)
      .then(() => refreshFromBackend())
      .catch(reportError);
  };

  const handleTarget = (exe: string | null) => {
    if (!isTauriRuntime()) {
      setSnap((prev) => ({
        ...prev,
        targetApp: exe,
        destinationLabel: exe
          ? `Private (${exe}) → ${prev.settings.provider}`
          : `Screen → ${prev.settings.provider}`,
      }));
      return;
    }
    void setTargetApp(exe)
      .then(() => refreshFromBackend())
      .catch(reportError);
  };

  const handleLive = (on: boolean) => {
    if (!isTauriRuntime()) {
      setSnap((prev) => ({
        ...prev,
        liveOn: on,
        statusLabel: on ? "Live active" : "Ready",
        statusTone: on ? "active" : "ready",
      }));
      return;
    }
    void setLiveMode(on)
      .then(() => refreshFromBackend())
      .catch(reportError);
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
    if (!isTauriRuntime()) {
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
      return;
    }
    void submitTask(text, mode)
      .then(() => refreshFromBackend())
      .catch(reportError);
  };

  const handleStop = () => {
    if (!isTauriRuntime()) {
      setSnap((prev) => ({
        ...prev,
        activeTask: null,
        statusLabel: "Stopped",
        statusTone: "paused",
        micActive: false,
      }));
      return;
    }
    void stopActiveTask()
      .then(() => refreshFromBackend())
      .catch(reportError);
  };

  const handleSaveKey = (provider: string, key: string) => {
    if (!isTauriRuntime()) {
      setSnap((prev) => ({
        ...prev,
        hasKeyForProvider: { ...prev.hasKeyForProvider, [provider]: true },
      }));
      return;
    }
    void saveApiKey(provider, key)
      .then(() => refreshFromBackend())
      .catch(reportError);
  };

  const handleDeleteKey = (provider: string) => {
    if (!isTauriRuntime()) {
      setSnap((prev) => ({
        ...prev,
        hasKeyForProvider: { ...prev.hasKeyForProvider, [provider]: false },
      }));
      return;
    }
    void deleteApiKey(provider)
      .then(() => refreshFromBackend())
      .catch(reportError);
  };

  const handleInstallSpeech = (id: LocalSpeechModel["id"]) => {
    if (!isTauriRuntime()) {
      setSnap((prev) => ({
        ...prev,
        speechModels: prev.speechModels.map((m) => (m.id === id ? { ...m, status: "installed" } : m)),
      }));
      return;
    }
    void installSpeechModel(id).catch(reportError);
  };

  const handleRemoveSpeech = (id: LocalSpeechModel["id"]) => {
    if (!isTauriRuntime()) {
      setSnap((prev) => ({
        ...prev,
        speechModels: prev.speechModels.map((m) => (m.id === id ? { ...m, status: "missing" } : m)),
      }));
      return;
    }
    void removeSpeechModel(id).catch(reportError);
  };

  const handleConfirm = (confirmId: string, approved: boolean) => {
    if (!isTauriRuntime()) {
      setSnap((prev) => ({
        ...prev,
        confirm: null,
        statusLabel: approved ? "Running" : "Cancelled",
        statusTone: approved ? "active" : "ready",
      }));
      return;
    }
    void replyConfirm(confirmId, approved)
      .then(() => refreshFromBackend())
      .catch(reportError);
  };

  const handleClearDrawings = () => {
    if (!isTauriRuntime()) {
      setSnap((prev) => ({ ...prev, drawings: [] }));
      return;
    }
    void clearDrawings()
      .then(() => refreshFromBackend())
      .catch(reportError);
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
        <Show
          when={snap().settings.showFloatingDot ?? true}
          fallback={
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
                  requestSettingsWindow("settings");
                }}
                onOpenHistory={() => {
                  setShowHistoryInSettings(true);
                  requestSettingsWindow("history");
                }}
                onDismissAnswer={handleDismissAnswer}
              />
            </div>
          }
        >
          <FloatingDotShell
            snapshot={snap()}
            onDotPositionChange={(dotX, dotY) => patchSettings({ dotX, dotY })}
            onDotDrag={(collapsed, startDotX, startDotY, deltaX, deltaY) =>
              dragPopoverDot(collapsed, startDotX, startDotY, deltaX, deltaY).catch(() => null)
            }
            onExpandedChange={async (isOpen) => {
              return setPopoverBounds(
                !isOpen,
                snap().settings.dotX ?? 0.96,
                snap().settings.dotY ?? 0.78,
              ).catch((err) => {
                reportError(err);
                return null;
              });
            }}
            onSubmit={handleSubmit}
            onStop={handleStop}
            onModeChange={handleMode}
            onTargetChange={handleTarget}
            onToggleLive={handleLive}
            onToggleMic={handleMic}
            onOpenSettings={() => {
              setShowHistoryInSettings(false);
              requestSettingsWindow("settings");
            }}
            onOpenHistory={() => {
              setShowHistoryInSettings(true);
              requestSettingsWindow("history");
            }}
            onDismissAnswer={handleDismissAnswer}
          />
        </Show>
      </Show>

      <Show when={kind() === "onboarding"}>
        <div class="flex h-screen w-screen flex-col overflow-hidden bg-hd-void">
          <Show when={snap().answerIsProblem && snap().answer}>
            {(msg) => (
              <div
                role="alert"
                class="flex shrink-0 items-center justify-between gap-3 border-b border-hd-cutaway/35 bg-hd-cutaway/12 px-4 py-2 text-[11px] text-hd-ink"
              >
                <span class="min-w-0 truncate">{msg()}</span>
                <button
                  type="button"
                  onClick={handleDismissAnswer}
                  class="shrink-0 text-[10.5px] font-medium text-hd-ink2 hover:text-hd-ink cursor-pointer"
                >
                  Dismiss
                </button>
              </div>
            )}
          </Show>
          <div class="min-h-0 flex-1 overflow-hidden">
            <OnboardingView
              fullWindow
              snapshot={snap()}
              onSaveKey={handleSaveKey}
              onSelectProvider={(provider, model) => patchSettings({ provider, model })}
              onAcceptConsent={() => patchSettings({ consentAccepted: true })}
              onInstallSpeech={handleInstallSpeech}
              onComplete={() => {
                patchSettings({ onboardingComplete: true });
                void openWindow("popover");
                void hideWindow("onboarding");
              }}
            />
          </div>
        </div>
      </Show>

      <Show when={kind() === "settings"}>
        <div class="flex h-screen w-screen flex-col overflow-hidden bg-hd-void">
          <Show when={snap().answerIsProblem && snap().answer}>
            {(msg) => (
              <div
                role="alert"
                class="flex shrink-0 items-center justify-between gap-3 border-b border-hd-cutaway/35 bg-hd-cutaway/12 px-4 py-2 text-[11px] text-hd-ink"
              >
                <span class="min-w-0 truncate">{msg()}</span>
                <button
                  type="button"
                  onClick={handleDismissAnswer}
                  class="shrink-0 text-[10.5px] font-medium text-hd-ink2 hover:text-hd-ink cursor-pointer"
                >
                  Dismiss
                </button>
              </div>
            )}
          </Show>
          <div class="min-h-0 flex-1 overflow-hidden">
            <Show
              when={!showHistoryInSettings()}
              fallback={
                <HistoryView
                  fullWindow
                  snapshot={snap()}
                  onReplay={(item) => handleSubmit(item.title, "dry-run")}
                  onBackToSettings={() => {
                    setShowHistoryInSettings(false);
                    try {
                      window.localStorage.setItem(
                        SETTINGS_VIEW_KEY,
                        JSON.stringify({ view: "settings", ts: Date.now() }),
                      );
                    } catch {
                      // Ignore storage errors.
                    }
                  }}
                />
              }
            >
              <SettingsView
                fullWindow
                snapshot={snap()}
                onUpdate={patchSettings}
                onModeChange={handleMode}
                onSaveKey={handleSaveKey}
                onDeleteKey={handleDeleteKey}
                onInstallSpeech={handleInstallSpeech}
                onRemoveSpeech={handleRemoveSpeech}
                onCopyReport={() => void copyDiagnosticReport()}
                onRunOnboarding={() => void openWindow("onboarding")}
              />
            </Show>
          </div>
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
          <div class="flex h-screen w-screen items-center justify-center overflow-hidden p-2">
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
          onDeleteKey={handleDeleteKey}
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
