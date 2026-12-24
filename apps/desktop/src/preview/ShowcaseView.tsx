import { For, Show, createSignal } from "solid-js";
import type {
  AgentMode,
  AppSettings,
  CompanionState,
  UiSnapshot,
} from "../shared/types";
import { HellDiveMark } from "../shared/components/HellDiveMark";
import { Badge, Button, SegmentedControl } from "../shared/components/Primitives";
import { PopoverView } from "../popover/PopoverView";
import { OnboardingView } from "../onboarding/OnboardingView";
import { SettingsView } from "../settings/SettingsView";
import { HistoryView } from "../history/HistoryView";
import { OverlayView } from "../overlay/OverlayView";
import { ConfirmPill } from "../confirm/ConfirmPill";

type Section = "popover" | "onboarding" | "settings" | "history" | "overlay" | "states";

const ALL_STATES: Array<{ state: CompanionState; title: string; subtitle: string; label: string }> = [
  { state: "idle", title: "Idle", subtitle: "Follows your cursor", label: "Idle" },
  { state: "listening", title: "Listening", subtitle: "Rings follow your voice", label: "Listening" },
  { state: "thinking", title: "Thinking", subtitle: "Mint light shimmer", label: "Thinking" },
  { state: "working", title: "Working", subtitle: "Flies, leaves emerald trail", label: "Working" },
  { state: "paused", title: "Paused", subtitle: "Calm amber and still", label: "Paused" },
  { state: "error", title: "Error", subtitle: "One shake, plain words", label: "Can't find Search" },
  { state: "done", title: "Done", subtitle: "Landed, verified", label: "Done" },
];

/**
 * Interactive browser preview gallery (`?window=preview`) — lets the team inspect
 * every HellDive screen, companion state, confirmation pill, and draw primitive immediately.
 */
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
  onInstallSpeech: (id: UiSnapshot["speechModels"][number]["id"]) => void;
  onRemoveSpeech: (id: UiSnapshot["speechModels"][number]["id"]) => void;
  onCopyReport: () => void;
  onReplyConfirm: (confirmId: string, approved: boolean) => void;
  onClearDrawings: () => void;
  onRestoreDrawings: () => void;
  onClearHistory: () => void;
}) {
  const [section, setSection] = createSignal<Section>("popover");
  const [toast, setToast] = createSignal<string | null>(null);

  const flash = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast(null), 2200);
  };

  return (
    <div class="hd-grid-bg min-h-screen w-full bg-hd-void text-hd-green-50 p-6">
      <div class="mx-auto max-w-[1040px]">
        {/* Gallery Header */}
        <header class="mb-6 flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
          <div class="flex items-center gap-3">
            <HellDiveMark size={38} state="working" />
            <div>
              <div class="flex items-center gap-2">
                <h1 class="text-xl font-semibold tracking-tight text-hd-green-50">HellDive UI Studio</h1>
                <Badge>Obsidian · Emerald</Badge>
              </div>
              <p class="text-xs text-hd-sage">
                SolidJS + Tailwind CSS v4 + Tauri v2 · Interactive preview (browser mock mode)
              </p>
            </div>
          </div>

          <Show when={toast()}>
            <div class="rounded-lg border border-hd-green-400/45 bg-hd-green-950/90 px-3 py-1.5 font-mono text-xs text-hd-green-200 shadow-lg">
              {toast()}
            </div>
          </Show>
        </header>

        {/* View Switcher */}
        <div class="mb-6">
          <SegmentedControl<Section>
            ariaLabel="UI screen preview"
            value={section()}
            onChange={setSection}
            options={[
              { value: "popover", label: "Popover" },
              { value: "onboarding", label: "Onboarding" },
              { value: "settings", label: "Settings" },
              { value: "history", label: "History" },
              { value: "overlay", label: "Overlay & Ink" },
              { value: "states", label: "7 States & Pill" },
            ]}
          />
        </div>

        {/* Rendered View */}
        <div class="flex justify-center py-2">
          <Show when={section() === "popover"}>
            <div class="flex flex-col items-center gap-6">
              <PopoverView
                snapshot={props.snapshot}
                onSubmit={(t, m) => {
                  props.onSubmit(t, m);
                  flash(`Dispatched (${m}): ${t}`);
                }}
                onStop={() => {
                  props.onStop();
                  flash("Stopped active task");
                }}
                onModeChange={props.onModeChange}
                onTargetChange={props.onTargetChange}
                onToggleLive={props.onToggleLive}
                onToggleMic={props.onToggleMic}
                onOpenSettings={() => setSection("settings")}
                onOpenHistory={() => setSection("history")}
              />
              <Show when={props.snapshot.confirm}>
                {(prompt) => (
                  <ConfirmPill
                    prompt={prompt()}
                    onReply={(id, ok) => {
                      props.onReplyConfirm(id, ok);
                      flash(ok ? "Confirmation approved" : "Confirmation cancelled");
                    }}
                  />
                )}
              </Show>
            </div>
          </Show>

          <Show when={section() === "onboarding"}>
            <OnboardingView
              snapshot={props.snapshot}
              onSaveKey={(p, _k) => {
                props.onSaveKey(p, _k);
                flash(`Saved ${p} key to Credential Manager (write-only)`);
              }}
              onSelectProvider={(provider, model) => props.onUpdateSettings({ provider, model })}
              onAcceptConsent={() => {
                props.onUpdateSettings({ consentAccepted: true });
                flash("Consent recorded");
              }}
              onInstallSpeech={(id) => {
                props.onInstallSpeech(id);
                flash(`Installed ${id}`);
              }}
              onComplete={() => {
                props.onUpdateSettings({ onboardingComplete: true });
                setSection("popover");
                flash("Onboarding finished");
              }}
            />
          </Show>

          <Show when={section() === "settings"}>
            <SettingsView
              snapshot={props.snapshot}
              onUpdate={(patch) => props.onUpdateSettings(patch)}
              onSaveKey={(p, k) => {
                props.onSaveKey(p, k);
                flash(`Updated ${p} key (write-only)`);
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
                flash("Copied sanitized report");
              }}
            />
          </Show>

          <Show when={section() === "history"}>
            <HistoryView
              snapshot={props.snapshot}
              onReplay={(item) => flash(`Replaying "${item.title}" through safety gate`)}
              onSaveRoutine={(item) => flash(`Saved routine for "${item.title}"`)}
              onClear={() => {
                props.onClearHistory();
                flash("History cleared");
              }}
            />
          </Show>

          <Show when={section() === "overlay"}>
            <div class="w-full space-y-3">
              <div class="flex items-center justify-between">
                <p class="text-xs text-hd-sage">
                  Transparent click-through overlay (`WDA_EXCLUDEFROMCAPTURE`): box, step badge,
                  curved arrow, circle, highlighter marker, glass card, answer card, trail & speculative target.
                </p>
                <div class="flex gap-2">
                  <Button size="sm" variant="ghost" onClick={props.onClearDrawings}>
                    Clear ink
                  </Button>
                  <Button size="sm" variant="secondary" onClick={props.onRestoreDrawings}>
                    Restore sample ink
                  </Button>
                </div>
              </div>
              <OverlayView
                contained
                companion={props.snapshot.companion}
                drawings={props.snapshot.drawings}
                onClearDrawings={props.onClearDrawings}
                onStop={() => flash("Companion Stop pressed")}
                onInsertAnswer={() => flash("Inserted answer via safety gate")}
              />
            </div>
          </Show>

          <Show when={section() === "states"}>
            <div class="w-full space-y-6">
              <div class="grid grid-cols-2 gap-3 sm:grid-cols-4 lg:grid-cols-7">
                <For each={ALL_STATES}>
                  {(entry) => (
                    <div class="hd-card flex flex-col items-center rounded-xl p-4 text-center">
                      <div class="flex h-16 items-center justify-center">
                        <HellDiveMark size={42} state={entry.state} micLevel={0.7} />
                      </div>
                      <div class="mt-2 h-6 flex items-center">
                        <Show when={entry.state !== "idle"}>
                          <span class="rounded-full border border-[var(--hd-border)] bg-hd-black px-2 py-0.5 text-[10px] font-medium text-hd-green-100 whitespace-nowrap">
                            {entry.label}
                          </span>
                        </Show>
                      </div>
                      <div class="mt-2 text-xs font-semibold text-hd-green-50">{entry.title}</div>
                      <div class="mt-0.5 text-[10.5px] text-hd-muted">{entry.subtitle}</div>
                    </div>
                  )}
                </For>
              </div>

              <div class="hd-card flex flex-col items-center gap-4 rounded-2xl p-6">
                <div class="text-xs font-medium uppercase tracking-wider text-hd-muted">
                  Anti-type-ahead Confirmation Pill
                </div>
                <ConfirmPill
                  prompt={{
                    confirmId: "demo_c",
                    summary: 'Press "Send" in Slack',
                    detail: "Even with confirmations off, sends & credentials ask first.",
                    countdownS: 30,
                    totalS: 60,
                    alwaysAsk: true,
                    riskTag: "send",
                  }}
                  onReply={(_id, ok) => flash(ok ? "Approved (Now)" : "Cancelled")}
                />
              </div>
            </div>
          </Show>
        </div>
      </div>
    </div>
  );
}
