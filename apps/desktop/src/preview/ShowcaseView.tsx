import { For, Show, createEffect, createSignal, onCleanup } from "solid-js";
import type { AgentMode, AppSettings, CompanionState, DrawItem, UiSnapshot } from "../shared/types";
import { HellDiveMark } from "../shared/components/HellDiveMark";
import { SecondaryButton } from "../shared/components/Primitives";
import { PopoverView } from "../popover/PopoverView";
import { OnboardingView } from "../onboarding/OnboardingView";
import { SettingsView } from "../settings/SettingsView";
import { HistoryView } from "../history/HistoryView";
import { LabelPill, OverlayView } from "../overlay/OverlayView";
import { ConfirmPill } from "../confirm/ConfirmPill";
import { FloatingDotShell } from "../dot/FloatingDotShell";

type Section = "dot" | "popover" | "onboarding" | "settings" | "history" | "overlay" | "states";

const TABS: Array<{ id: Section; label: string }> = [
  { id: "dot", label: "Dot + Genie" },
  { id: "popover", label: "Popover" },
  { id: "onboarding", label: "Onboarding" },
  { id: "settings", label: "Settings" },
  { id: "history", label: "History" },
  { id: "overlay", label: "Overlay" },
  { id: "states", label: "States" },
];

const ALL_STATES: Array<{ state: CompanionState; title: string; subtitle: string; label: string }> = [
  { state: "idle", title: "Idle", subtitle: "Follows cursor", label: "Idle" },
  { state: "listening", title: "Listening", subtitle: "Voice rings", label: "Listening" },
  { state: "thinking", title: "Thinking", subtitle: "Light shimmer", label: "Thinking" },
  { state: "working", title: "Working", subtitle: "Flies, trail", label: "Working" },
  { state: "paused", title: "Paused", subtitle: "Still, waiting", label: "Paused" },
  { state: "error", title: "Error", subtitle: "Single shake", label: "Can't find Search" },
  { state: "done", title: "Done", subtitle: "Verified", label: "Done" },
];

export function ShowcaseView(props: {
  snapshot: UiSnapshot;
  onUpdateSettings: (patch: Partial<AppSettings>) => void;
  onModeChange: (mode: AgentMode) => void;
  onTargetChange: (exe: string | null) => void;
  onToggleLive: (on: boolean) => void;
  onToggleMic: () => void;
  onSubmit: (text: string, mode: AgentMode) => void;
  onStop: () => void;
  onSaveKey: (provider: string, key: string) => void;
  onDeleteKey: (provider: string) => void;
  onInstallSpeech: (id: UiSnapshot["speechModels"][number]["id"]) => void;
  onRemoveSpeech: (id: UiSnapshot["speechModels"][number]["id"]) => void;
  onCopyReport: () => void;
  onReplyConfirm: (confirmId: string, approved: boolean) => void;
  onClearDrawings: () => void;
  onRestoreDrawings: () => void;
  onDismissAnswer: () => void;
}) {
  const [section, setSection] = createSignal<Section>("dot");
  const [dotState, setDotState] = createSignal<CompanionState | undefined>(undefined);
  const [toast, setToast] = createSignal<string | null>(null);
  const [benchActive, setBenchActive] = createSignal(false);
  const [benchDrawings, setBenchDrawings] = createSignal<DrawItem[] | null>(null);
  const [benchStats, setBenchStats] = createSignal<{ fps: number; avgMs: number; p95Ms: number } | null>(null);
  const [overlayPaused, setOverlayPaused] = createSignal(false);
  const [overlaySecureBlocked, setOverlaySecureBlocked] = createSignal(false);

  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  const flash = (msg: string) => {
    setToast(msg);
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      toastTimer = undefined;
      setToast(null);
    }, 2000);
  };

  let benchRaf = 0;
  const stopBench = () => {
    if (benchRaf) {
      cancelAnimationFrame(benchRaf);
      benchRaf = 0;
    }
    setBenchActive(false);
    setBenchDrawings(null);
  };

  const buildBenchFrame = (t: number): DrawItem[] => {
    const items: DrawItem[] = [];
    const palette = ["green", "amber", "cyan", "orange", "blue", "purple", "red", "white"];
    // 28 generated items (10 kept + 18 non-kept) so eviction caps at 24 visible / 8 kept.
    for (let i = 0; i < 28; i++) {
      const phase = t * 0.002 + i * 0.45;
      const cx = 100 + ((i % 7) * 115) + Math.sin(phase) * 18;
      const cy = 70 + Math.floor(i / 7) * 95 + Math.cos(phase * 1.1) * 14;
      const color = palette[i % palette.length];
      const keep = i < 10;
      if (i % 4 === 0) {
        const pts: Array<[number, number]> = [];
        for (let p = 0; p < 16; p++) {
          pts.push([cx + p * 6, cy + Math.sin(phase + p * 0.5) * 14]);
        }
        items.push({ id: `b_${i}`, kind: "pen", color, width: 2.5, points: pts, keep });
      } else if (i % 4 === 1) {
        items.push({ id: `b_${i}`, kind: "box", color, x: cx - 32, y: cy - 18, w: 64, h: 36, text: keep ? `kept #${i}` : undefined, keep });
      } else if (i % 4 === 2) {
        items.push({ id: `b_${i}`, kind: "arrow", color, x1: cx - 36, y1: cy + 16, x2: cx + 36, y2: cy - 16, keep });
      } else {
        items.push({ id: `b_${i}`, kind: "marker", color, width: 10, points: [[cx - 28, cy], [cx + 28, cy + Math.sin(phase) * 8]], keep });
      }
    }
    return items;
  };

  createEffect(() => {
    if (!benchActive() || section() !== "overlay") {
      if (benchRaf) {
        cancelAnimationFrame(benchRaf);
        benchRaf = 0;
      }
      if (section() !== "overlay" && benchActive()) {
        setBenchActive(false);
        setBenchDrawings(null);
      }
      return;
    }

    const deltas: number[] = [];
    let last = performance.now();
    let lastReport = last;
    const tick = (now: number) => {
      const dt = now - last;
      last = now;
      if (dt > 0 && dt < 500) {
        deltas.push(dt);
        if (deltas.length > 90) deltas.shift();
      }
      setBenchDrawings(buildBenchFrame(now));
      if (now - lastReport >= 350 && deltas.length > 4) {
        lastReport = now;
        const avg = deltas.reduce((a, b) => a + b, 0) / deltas.length;
        const sorted = [...deltas].sort((a, b) => a - b);
        const p95 = sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))];
        setBenchStats({ fps: Math.round(1000 / avg), avgMs: Number(avg.toFixed(1)), p95Ms: Number(p95.toFixed(1)) });
      }
      benchRaf = requestAnimationFrame(tick);
    };
    benchRaf = requestAnimationFrame(tick);
  });

  onCleanup(() => {
    if (toastTimer) clearTimeout(toastTimer);
    stopBench();
  });

  return (
    <div class="min-h-screen w-full bg-hd-void text-hd-ink flex flex-col">
      {/* Minimal understated top switcher bar */}
      <header class="flex h-[48px] shrink-0 items-center justify-between gap-4 border-b border-[var(--hd-hairline)] px-6">
        <div class="flex items-center gap-2">
          <HellDiveMark size={18} state="idle" />
          <span class="text-[12.5px] font-semibold tracking-[-0.02em] text-hd-ink">HellDive</span>
          <span class="text-[10.5px] text-hd-ink3">0.1.0</span>
        </div>

        <nav aria-label="Preview views" class="flex items-center gap-1 overflow-x-auto">
          <For each={TABS}>
            {(tab) => {
              const active = () => section() === tab.id;
              return (
                <button
                  type="button"
                  onClick={() => setSection(tab.id)}
                  class={`relative h-[48px] px-2.5 text-[11px] font-medium transition-colors cursor-pointer whitespace-nowrap ${
                    active() ? "text-hd-ink" : "text-hd-ink3 hover:text-hd-ink2"
                  }`}
                >
                  {tab.label}
                  <Show when={active()}>
                    <span class="absolute bottom-0 left-2 right-2 h-[1.5px] bg-hd-canopy" />
                  </Show>
                </button>
              );
            }}
          </For>
        </nav>

        <div class="min-w-[140px] flex justify-end">
          <Show when={toast()}>
            <span class="rounded-[5px] border border-[var(--hd-hairline-strong)] bg-hd-sunken px-2 py-0.5 text-[10px] text-hd-canopy-hi truncate max-w-[200px]">
              {toast()}
            </span>
          </Show>
        </div>
      </header>

      {/* Open matte canvas */}
      <main class="flex flex-1 items-center justify-center p-8">
        <div class="flex w-full max-w-[1040px] justify-center">
          <Show when={section() === "dot"}>
            <div class="flex w-full flex-col items-center gap-4">
              <FloatingDotShell
                contained
                snapshot={props.snapshot}
                dotStateOverride={dotState()}
                onDotPositionChange={(dotX, dotY) => {
                  props.onUpdateSettings({ dotX, dotY });
                  flash(`Placed at ${Math.round(dotX * 100)}%, ${Math.round(dotY * 100)}%`);
                }}
                onSubmit={(t, m) => {
                  props.onSubmit(t, m);
                  flash(`Dispatched (${m})`);
                }}
                onStop={() => {
                  props.onStop();
                  flash("Stopped");
                }}
                onModeChange={props.onModeChange}
                onTargetChange={props.onTargetChange}
                onToggleLive={props.onToggleLive}
                onToggleMic={props.onToggleMic}
                onOpenSettings={() => setSection("settings")}
                onOpenHistory={() => setSection("history")}
                onDismissAnswer={props.onDismissAnswer}
              />
              <div class="flex flex-wrap items-center justify-center gap-1.5">
                <span class="mr-1 text-[10.5px] text-hd-ink3">Dot state:</span>
                <For each={ALL_STATES}>
                  {(entry) => (
                    <button
                      type="button"
                      onClick={() =>
                        setDotState((cur) => (cur === entry.state ? undefined : entry.state))
                      }
                      class={`h-[24px] rounded-[6px] border px-2.5 text-[10.5px] transition-colors cursor-pointer ${
                        dotState() === entry.state
                          ? "border-hd-canopy/60 bg-hd-canopy/14 font-semibold text-hd-ink"
                          : "border-[var(--hd-hairline)] bg-hd-sunken text-hd-ink2 hover:text-hd-ink"
                      }`}
                    >
                      {entry.title}
                    </button>
                  )}
                </For>
              </div>
            </div>
          </Show>

          <Show when={section() === "popover"}>
            <div class="flex flex-col items-center gap-7">
              <PopoverView
                snapshot={props.snapshot}
                onSubmit={(t, m) => {
                  props.onSubmit(t, m);
                  flash(`Dispatched (${m})`);
                }}
                onStop={() => {
                  props.onStop();
                  flash("Stopped");
                }}
                onModeChange={props.onModeChange}
                onTargetChange={props.onTargetChange}
                onToggleLive={props.onToggleLive}
                onToggleMic={props.onToggleMic}
                onOpenSettings={() => setSection("settings")}
                onOpenHistory={() => setSection("history")}
                onDismissAnswer={props.onDismissAnswer}
              />
              <Show when={props.snapshot.confirm}>
                {(prompt) => (
                  <ConfirmPill
                    prompt={prompt()}
                    onReply={(id, ok) => {
                      props.onReplyConfirm(id, ok);
                      flash(ok ? "Approved" : "Cancelled");
                    }}
                  />
                )}
              </Show>
            </div>
          </Show>

          <Show when={section() === "onboarding"}>
            <OnboardingView
              snapshot={props.snapshot}
              onSaveKey={(p, k) => {
                props.onSaveKey(p, k);
                flash(`Saved ${p} key`);
              }}
              onSelectProvider={(provider, model) => props.onUpdateSettings({ provider, model })}
              onAcceptConsent={() => {
                props.onUpdateSettings({ consentAccepted: true });
                flash("Consent saved");
              }}
              onInstallSpeech={(id) => {
                props.onInstallSpeech(id);
                flash(`Installed ${id}`);
              }}
              onComplete={() => {
                props.onUpdateSettings({ onboardingComplete: true });
                setSection("popover");
                flash("Setup complete");
              }}
            />
          </Show>

          <Show when={section() === "settings"}>
            <SettingsView
              snapshot={props.snapshot}
              onUpdate={props.onUpdateSettings}
              onModeChange={props.onModeChange}
              onSaveKey={(p, k) => {
                props.onSaveKey(p, k);
                flash(`Saved ${p} key`);
              }}
              onDeleteKey={(p) => {
                props.onDeleteKey(p);
                flash(`Removed ${p} key`);
              }}
              onInstallSpeech={(id) => {
                props.onInstallSpeech(id);
                flash(`Installed ${id}`);
              }}
              onRemoveSpeech={(id) => {
                props.onRemoveSpeech(id);
                flash(`Removed ${id}`);
              }}
              onCopyReport={() => {
                props.onCopyReport();
                flash("Report copied");
              }}
              onRunOnboarding={() => setSection("onboarding")}
            />
          </Show>

          <Show when={section() === "history"}>
            <HistoryView
              snapshot={props.snapshot}
              onReplay={(item) => flash(`Replay: ${item.title}`)}
            />
          </Show>

          <Show when={section() === "overlay"}>
            <div class="w-full space-y-3">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex items-center gap-2 text-[11px] text-hd-ink3">
                  <span>Click-through overlay (WDA_EXCLUDEFROMCAPTURE)</span>
                  <Show when={benchStats()}>
                    {(st) => (
                      <span class="rounded-[5px] border border-[var(--hd-hairline)] bg-hd-sunken px-2 py-0.5 text-[10px] tabular-nums text-hd-canopy-hi">
                        {st().fps} fps · avg {st().avgMs} ms · p95 {st().p95Ms} ms
                      </span>
                    )}
                  </Show>
                </div>
                <div class="flex flex-wrap gap-2">
                  <SecondaryButton onClick={() => setOverlayPaused((v) => !v)}>
                    {overlayPaused() ? "Resume" : "Pause"}
                  </SecondaryButton>
                  <SecondaryButton onClick={() => setOverlaySecureBlocked((v) => !v)}>
                    {overlaySecureBlocked() ? "Show over field" : "Secure field"}
                  </SecondaryButton>
                  <SecondaryButton
                    onClick={() => {
                      if (benchActive()) {
                        stopBench();
                      } else {
                        setBenchStats(null);
                        setBenchActive(true);
                      }
                    }}
                  >
                    {benchActive() ? "Stop benchmark" : "60 fps benchmark"}
                  </SecondaryButton>
                  <SecondaryButton
                    onClick={() => {
                      stopBench();
                      props.onClearDrawings();
                    }}
                  >
                    Clear
                  </SecondaryButton>
                  <SecondaryButton
                    onClick={() => {
                      stopBench();
                      props.onRestoreDrawings();
                    }}
                  >
                    Restore
                  </SecondaryButton>
                </div>
              </div>
              <OverlayView
                contained
                companion={props.snapshot.companion}
                drawings={benchDrawings() ?? props.snapshot.drawings}
                drawPaused={overlayPaused()}
                secureFieldBlocked={overlaySecureBlocked()}
                onClearDrawings={() => {
                  stopBench();
                  props.onClearDrawings();
                }}
                onStop={() => flash("Stop")}
                onInsertAnswer={() => flash("Inserted")}
              />
            </div>
          </Show>

          <Show when={section() === "states"}>
            <div class="w-full space-y-6">
              <div class="grid grid-cols-2 gap-[10px] sm:grid-cols-4 lg:grid-cols-7">
                <For each={ALL_STATES}>
                  {(entry) => (
                    <div class="flex flex-col overflow-hidden rounded-[10px] border border-[var(--hd-hairline)] bg-hd-sunken">
                      <div class="flex h-[122px] flex-col items-center justify-center gap-[14px] px-2">
                        <HellDiveMark size={34} state={entry.state} micLevel={0.72} />
                        <div class="flex h-[26px] items-center justify-center">
                          <Show when={entry.state !== "idle"}>
                            <LabelPill
                              state={entry.state}
                              label={entry.label}
                              onStop={() => flash(`Stop (${entry.title})`)}
                            />
                          </Show>
                        </div>
                      </div>
                      <div class="border-t border-[var(--hd-hairline)] bg-hd-surface px-[11px] py-[9px]">
                        <div class="text-[11.5px] font-semibold text-hd-ink">{entry.title}</div>
                        <div class="mt-[1px] truncate text-[9.5px] text-hd-ink3">
                          {entry.subtitle}
                        </div>
                      </div>
                    </div>
                  )}
                </For>
              </div>

              <div class="flex flex-col items-center gap-3 rounded-[10px] border border-[var(--hd-hairline)] bg-hd-sunken py-8 px-4">
                <span class="text-[10px] uppercase tracking-[0.06em] text-hd-ink3">
                  Confirmation capsule · 350 ms arming delay
                </span>
                <ConfirmPill
                  prompt={{
                    confirmId: "demo_c",
                    summary: "Press Search",
                    detail: "Always asks before sending or deleting.",
                    countdownS: 30,
                    totalS: 60,
                    alwaysAsk: true,
                    riskTag: "send",
                  }}
                  onReply={(_id, ok) => flash(ok ? "Approved" : "Cancelled")}
                />
              </div>
            </div>
          </Show>
        </div>
      </main>
    </div>
  );
}
