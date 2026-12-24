import { For, Show, createSignal } from "solid-js";
import {
  Check,
  Clock,
  Eye,
  Lock,
  Mic,
  Radio,
  Send,
  Settings,
  Square,
  Sparkles,
  Shield,
} from "lucide-solid";
import type { AgentMode, TargetWindow, UiSnapshot } from "../shared/types";
import { HellDiveMark } from "../shared/components/HellDiveMark";
import { IconButton, Kbd, SegmentedControl, StatusDot } from "../shared/components/Primitives";

const MODE_COPY: Record<AgentMode, string> = {
  "dry-run": "Plans steps and shows targets. Clicks or types nothing.",
  background: "Works inside the target app. Your pointer stays put.",
  drive: "Uses your real mouse and keyboard. Move to take over.",
  guide: "Explains and draws on screen. Never clicks or types.",
};

const INSTANT_CHIPS = ["Scroll down", "Next tab", "Find on page", "Zoom in"];

export function PopoverView(props: {
  snapshot: UiSnapshot;
  onSubmit: (text: string, mode: AgentMode) => void;
  onStop: () => void;
  onModeChange: (mode: AgentMode) => void;
  onTargetChange: (exe: string | null) => void;
  onToggleLive: (on: boolean) => void;
  onToggleMic: () => void;
  onOpenSettings: () => void;
  onOpenHistory: () => void;
}) {
  const [prompt, setPrompt] = createSignal("");
  const [pickerOpen, setPickerOpen] = createSignal(false);

  const handleSubmit = (e?: Event) => {
    e?.preventDefault();
    const text = prompt().trim();
    if (!text) return;
    props.onSubmit(text, props.snapshot.mode);
    setPrompt("");
  };

  const selectedWindow = (): TargetWindow | undefined =>
    props.snapshot.windows.find((w) => w.exe === props.snapshot.targetApp);

  return (
    <div class="hd-panel flex w-[400px] flex-col overflow-hidden rounded-2xl text-hd-green-50">
      {/* Header */}
      <header class="flex items-center justify-between gap-2 border-b border-[var(--hd-border)] px-4 py-3">
        <div class="flex items-center gap-2.5 min-w-0">
          <HellDiveMark size={24} state={props.snapshot.micActive ? "listening" : "idle"} />
          <div class="min-w-0">
            <div class="text-[14px] font-semibold tracking-tight text-hd-green-50 leading-none">
              HellDive
            </div>
            <div class="mt-1 flex items-center gap-1 truncate text-[10px] font-mono text-hd-green-400/90">
              <Eye class="h-3 w-3 shrink-0" />
              <span class="truncate">{props.snapshot.destinationLabel}</span>
            </div>
          </div>
        </div>
        <div class="flex items-center gap-1.5 shrink-0">
          <div class="mr-1 flex items-center gap-1.5 text-[11px] font-medium text-hd-sage">
            <StatusDot tone={props.snapshot.statusTone} />
            <span class="max-w-[96px] truncate">{props.snapshot.statusLabel}</span>
          </div>
          <IconButton label="Task history" onClick={props.onOpenHistory}>
            <Clock class="h-3.5 w-3.5" />
          </IconButton>
          <IconButton label="Settings" onClick={props.onOpenSettings}>
            <Settings class="h-3.5 w-3.5" />
          </IconButton>
        </div>
      </header>

      {/* Ask input + PTT mic ring */}
      <div class="px-4 pt-3.5 pb-2.5">
        <form
          onSubmit={handleSubmit}
          class="group flex items-center gap-2.5 rounded-xl border border-[var(--hd-border-strong)] bg-hd-black/95 px-2.5 py-2 transition-all focus-within:border-hd-green-400 focus-within:shadow-[0_0_24px_rgba(34,197,94,0.18)]"
        >
          <button
            type="button"
            aria-label={props.snapshot.micActive ? "Stop listening" : "Start push to talk"}
            onClick={props.onToggleMic}
            class={`relative flex h-9 w-9 shrink-0 items-center justify-center rounded-full border transition-all cursor-pointer ${
              props.snapshot.micActive
                ? "border-hd-lime bg-hd-green-500/25 text-hd-bright shadow-[0_0_20px_rgba(74,222,128,0.45)]"
                : "border-hd-green-500/55 bg-hd-green-950/70 text-hd-green-400 hover:bg-hd-green-500/18 hover:text-hd-green-200"
            }`}
          >
            <Show when={props.snapshot.micActive}>
              <span class="absolute inset-0 rounded-full border border-hd-lime/60 animate-hd-ring" />
            </Show>
            <Mic class="h-4 w-4" />
          </button>

          <input
            type="text"
            value={prompt()}
            onInput={(e) => setPrompt(e.currentTarget.value)}
            placeholder="Ask HellDive to do something"
            class="min-w-0 flex-1 bg-transparent text-[13.5px] text-hd-green-50 placeholder:text-hd-muted focus:outline-none"
          />

          <Show
            when={prompt().trim().length > 0}
            fallback={<Kbd>{props.snapshot.settings.pttShortcut}</Kbd>}
          >
            <button
              type="submit"
              aria-label="Send request"
              class="inline-flex h-7 w-7 items-center justify-center rounded-lg bg-hd-green-500 text-hd-void hover:bg-hd-green-400 transition-colors cursor-pointer"
            >
              <Send class="h-3.5 w-3.5" />
            </button>
          </Show>
        </form>

        {/* Live mic waveform (visible strictly while microphone is open) */}
        <Show when={props.snapshot.micActive}>
          <div class="mt-2 flex items-center gap-2 rounded-lg border border-hd-green-500/25 bg-hd-green-950/45 px-2.5 py-1.5">
            <span class="h-1.5 w-1.5 rounded-full bg-hd-lime animate-hd-breathe" />
            <span class="text-[11px] font-medium text-hd-green-300">Listening…</span>
            <div class="ml-auto flex h-3.5 items-end gap-[3px]">
              <For each={[0.45, 0.9, 0.6, 1.0, 0.5, 0.8, 0.35]}>
                {(h) => (
                  <span
                    class="w-[3px] rounded-full bg-hd-green-400 transition-all duration-150"
                    style={{ height: `${Math.max(3, Math.round(h * props.snapshot.micLevel * 18))}px` }}
                  />
                )}
              </For>
            </div>
          </div>
        </Show>

        {/* 4-Mode switcher */}
        <div class="mt-3">
          <SegmentedControl<AgentMode>
            ariaLabel="Execution mode"
            value={props.snapshot.mode}
            onChange={props.onModeChange}
            options={[
              { value: "dry-run", label: "Dry-run" },
              { value: "background", label: "Background" },
              {
                value: "drive",
                label: "Drive",
                badge: props.snapshot.settings.driveAllowed ? undefined : "locked",
              },
              { value: "guide", label: "Guide" },
            ]}
          />
          <div class="mt-2 flex items-center justify-between gap-2 text-[11.5px] text-hd-sage">
            <span class="leading-snug">{MODE_COPY[props.snapshot.mode]}</span>
            <Show when={props.snapshot.mode === "drive" && !props.snapshot.settings.driveAllowed}>
              <span class="inline-flex shrink-0 items-center gap-1 rounded-md border border-hd-amber/30 bg-hd-amber/10 px-1.5 py-0.5 text-[10px] text-hd-warn">
                <Lock class="h-2.5 w-2.5" /> Opt-in
              </span>
            </Show>
          </div>
        </div>

        {/* Target app + Live toggle row */}
        <div class="mt-2.5 flex items-center gap-2">
          <div class="relative flex-1 min-w-0">
            <button
              type="button"
              onClick={() => setPickerOpen((v) => !v)}
              class="flex w-full items-center justify-between gap-2 rounded-lg border border-[var(--hd-border)] bg-hd-surface/80 px-2.5 py-1.5 text-left text-[11.5px] text-hd-green-200 hover:border-[var(--hd-border-strong)] transition-colors cursor-pointer"
            >
              <span class="flex items-center gap-1.5 truncate">
                <Shield class="h-3 w-3 shrink-0 text-hd-green-400" />
                <span class="truncate">
                  {props.snapshot.targetApp
                    ? `Private: ${selectedWindow()?.exe ?? props.snapshot.targetApp}`
                    : "Whole screen"}
                </span>
              </span>
              <span class="text-[10px] text-hd-muted">Switch</span>
            </button>

            <Show when={pickerOpen()}>
              <div class="absolute left-0 right-0 top-[calc(100%+6px)] z-30 max-h-56 overflow-y-auto rounded-xl border border-[var(--hd-border-strong)] bg-hd-black p-1.5 shadow-2xl">
                <button
                  type="button"
                  onClick={() => {
                    props.onTargetChange(null);
                    setPickerOpen(false);
                  }}
                  class={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-xs cursor-pointer ${
                    props.snapshot.targetApp === null
                      ? "bg-hd-green-500/18 text-hd-green-100"
                      : "text-hd-sage hover:bg-hd-green-500/10 hover:text-hd-green-200"
                  }`}
                >
                  <span>Whole screen</span>
                  <span class="font-mono text-[10px] text-hd-muted">default</span>
                </button>
                <For each={props.snapshot.windows}>
                  {(win) => (
                    <button
                      type="button"
                      disabled={Boolean(win.blockedReason)}
                      title={win.blockedReason}
                      onClick={() => {
                        props.onTargetChange(win.exe);
                        setPickerOpen(false);
                      }}
                      class={`mt-0.5 flex w-full flex-col rounded-lg px-2.5 py-1.5 text-left transition-colors ${
                        win.blockedReason
                          ? "opacity-45 cursor-not-allowed"
                          : props.snapshot.targetApp === win.exe
                            ? "bg-hd-green-500/18 text-hd-green-100 cursor-pointer"
                            : "text-hd-green-200 hover:bg-hd-green-500/10 cursor-pointer"
                      }`}
                    >
                      <div class="flex items-center justify-between gap-2 text-xs font-medium">
                        <span class="truncate">{win.exe}</span>
                        <Show when={win.elevated}>
                          <span class="text-[9px] font-mono text-hd-warn">ADMIN</span>
                        </Show>
                        <Show when={win.blockedReason}>
                          <span class="text-[9px] font-mono text-hd-danger">BLOCKED</span>
                        </Show>
                      </div>
                      <span class="truncate text-[10.5px] text-hd-muted">{win.title}</span>
                    </button>
                  )}
                </For>
              </div>
            </Show>
          </div>

          <button
            type="button"
            disabled={Boolean(props.snapshot.liveDisabledReason)}
            title={props.snapshot.liveDisabledReason ?? "Toggle always-on Live voice & screen session"}
            onClick={() => props.onToggleLive(!props.snapshot.liveOn)}
            class={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-[11.5px] font-medium transition-all cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed shrink-0 ${
              props.snapshot.liveOn
                ? "border-hd-lime/60 bg-hd-green-500/22 text-hd-bright shadow-[0_0_16px_rgba(74,222,128,0.25)]"
                : "border-[var(--hd-border)] bg-hd-surface/80 text-hd-sage hover:border-[var(--hd-border-strong)] hover:text-hd-green-200"
            }`}
          >
            <Radio class="h-3 w-3" />
            <span>Live</span>
          </button>
        </div>
      </div>

      {/* Divider */}
      <div class="mx-4 border-t border-[var(--hd-border)]" />

      {/* Active task timeline */}
      <div class="px-4 py-3">
        <Show
          when={props.snapshot.activeTask}
          fallback={
            <div>
              <div class="mb-2 flex items-center gap-1.5 text-[11px] font-medium text-hd-muted">
                <Sparkles class="h-3 w-3 text-hd-green-400" />
                <span>Instant commands (~1 ms, no model call)</span>
              </div>
              <div class="flex flex-wrap gap-1.5">
                <For each={INSTANT_CHIPS}>
                  {(chip) => (
                    <button
                      type="button"
                      onClick={() => props.onSubmit(chip, props.snapshot.mode)}
                      class="rounded-full border border-[var(--hd-border)] bg-hd-surface px-2.5 py-1 text-[11px] text-hd-green-200 hover:border-hd-green-400/50 hover:bg-hd-elevated transition-colors cursor-pointer"
                    >
                      {chip}
                    </button>
                  )}
                </For>
              </div>
            </div>
          }
        >
          {(task) => (
            <div>
              <div class="mb-2 text-[11px] font-medium uppercase tracking-wider text-hd-muted">Now</div>
              <div class="rounded-xl border border-[var(--hd-border)] bg-hd-black/75 p-3">
                <div class="mb-3 flex items-center justify-between gap-2">
                  <div class="truncate text-[13.5px] font-semibold text-hd-green-50">
                    {task().title}
                  </div>
                  <div class="flex items-center gap-2 shrink-0">
                    <span class="font-mono text-[11px] text-hd-muted">{task().elapsedLabel}</span>
                    <button
                      type="button"
                      onClick={props.onStop}
                      class="inline-flex items-center gap-1.5 rounded-lg border border-hd-danger/35 bg-hd-danger/12 px-2 py-1 text-[11px] font-medium text-[#fecdd3] hover:bg-hd-danger/22 transition-colors cursor-pointer"
                    >
                      <Square class="h-2.5 w-2.5 fill-current" />
                      Stop
                    </button>
                  </div>
                </div>

                <ol class="relative space-y-2">
                  <For each={task().steps}>
                    {(step, idx) => (
                      <li class="relative flex items-center gap-2.5 text-[12.5px]">
                        {/* Vertical connector */}
                        <Show when={idx() < task().steps.length - 1}>
                          <span
                            class="absolute left-[9px] top-5 h-3.5 w-px"
                            style={{
                              background:
                                step.status === "done"
                                  ? "rgba(52, 211, 153, 0.35)"
                                  : "rgba(52, 211, 153, 0.12)",
                            }}
                          />
                        </Show>

                        {/* Step dot */}
                        <Show when={step.status === "done"}>
                          <span class="flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-full bg-hd-green-500/20 text-hd-green-400 border border-hd-green-500/35">
                            <Check class="h-2.5 w-2.5 stroke-[2.8]" />
                          </span>
                        </Show>
                        <Show when={step.status === "active"}>
                          <span class="h-[18px] w-[18px] shrink-0 rounded-full border-2 border-hd-amber shadow-[0_0_10px_rgba(234,179,8,0.45)]" />
                        </Show>
                        <Show when={step.status === "pending"}>
                          <span class="h-[18px] w-[18px] shrink-0 rounded-full border border-hd-dim" />
                        </Show>
                        <Show when={step.status === "error"}>
                          <span class="h-[18px] w-[18px] shrink-0 rounded-full border-2 border-hd-danger bg-hd-danger/20" />
                        </Show>

                        <span
                          class={`min-w-0 flex-1 truncate ${
                            step.status === "done"
                              ? "text-hd-green-100"
                              : step.status === "active"
                                ? "font-medium text-hd-green-50"
                                : step.status === "error"
                                  ? "text-[#fecdd3]"
                                  : "text-hd-muted"
                          }`}
                        >
                          {step.label}
                        </span>

                        <Show when={step.elapsedLabel}>
                          <span class="font-mono text-[11px] text-hd-muted">{step.elapsedLabel}</span>
                        </Show>
                        <Show when={step.countdownS !== undefined}>
                          <span class="font-mono text-[11px] font-medium text-hd-warn">
                            in {step.countdownS} s
                          </span>
                        </Show>
                      </li>
                    )}
                  </For>
                </ol>
              </div>
            </div>
          )}
        </Show>
      </div>

      {/* Footer kill-switch reminder */}
      <footer class="flex items-center justify-between border-t border-[var(--hd-border)] bg-hd-void/60 px-4 py-2 text-[10.5px] text-hd-muted">
        <span>
          Press <Kbd>Esc</Kbd> <Kbd>Esc</Kbd> to stop everything
        </span>
        <span class="font-mono text-hd-green-500/80">v0.1.0</span>
      </footer>
    </div>
  );
}
