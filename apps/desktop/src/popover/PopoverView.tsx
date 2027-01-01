import { For, Show, createEffect, createSignal, onCleanup } from "solid-js";
import {
  ArrowUp,
  ChevronDown,
  Clock,
  Eye,
  Layers,
  Lock,
  Mic,
  Monitor,
  MousePointer2,
  Radio,
  Settings,
  Sparkles,
} from "lucide-solid";
import type { AgentMode, TargetWindow, UiSnapshot } from "../shared/types";
import { HellDiveMark } from "../shared/components/HellDiveMark";
import {
  LinkButton,
  SecondaryButton,
  StatusDot,
  StepGlyph,
} from "../shared/components/Primitives";

const MODE_META: Record<AgentMode, { label: string; note: string; icon: typeof Eye }> = {
  "dry-run": {
    label: "Dry-run",
    note: "Plans and highlights targets without clicking or typing.",
    icon: Eye,
  },
  background: {
    label: "Background",
    note: "Acts inside the target app while your cursor stays free.",
    icon: Layers,
  },
  drive: {
    label: "Drive",
    note: "Controls your real mouse and keyboard. Move to take over.",
    icon: MousePointer2,
  },
  guide: {
    label: "Guide",
    note: "Draws step-by-step ink on screen. Never clicks or types.",
    icon: Sparkles,
  },
};

const MODES: AgentMode[] = ["dry-run", "background", "drive", "guide"];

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
  onDismissAnswer?: () => void;
}) {
  const [prompt, setPrompt] = createSignal("");
  const [pickerOpen, setPickerOpen] = createSignal(false);
  const [copiedAnswer, setCopiedAnswer] = createSignal(false);

  let footerRef: HTMLElement | undefined;
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  onCleanup(() => {
    if (copyTimer) clearTimeout(copyTimer);
  });

  createEffect(() => {
    if (!pickerOpen()) return;
    const onPointerDown = (e: MouseEvent) => {
      if (footerRef && !footerRef.contains(e.target as Node)) {
        setPickerOpen(false);
      }
    };
    document.addEventListener("mousedown", onPointerDown);
    onCleanup(() => document.removeEventListener("mousedown", onPointerDown));
  });

  const handleCopyAnswer = (text: string) => {
    navigator.clipboard?.writeText(text).catch(() => {});
    setCopiedAnswer(true);
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => {
      copyTimer = undefined;
      setCopiedAnswer(false);
    }, 1500);
  };

  const handleSubmit = (e?: Event) => {
    e?.preventDefault();
    const text = prompt().trim();
    if (!text) return;
    props.onSubmit(text, props.snapshot.mode);
    setPrompt("");
  };

  const selectedWindow = (): TargetWindow | undefined =>
    props.snapshot.windows.find((w) => w.exe === props.snapshot.targetApp);

  const isDemo = () => props.snapshot.settings.provider === "demo";
  const micScale = () => 1 + Math.min(1, Math.max(0, props.snapshot.micLevel ?? 0)) * 0.45;
  const activeModeNote = () =>
    isDemo() && props.snapshot.mode !== "guide"
      ? "Demo mode simulates plans offline and sends nothing."
      : MODE_META[props.snapshot.mode].note;

  return (
    <div class="hd-popover-shell flex max-h-[608px] w-[372px] flex-col overflow-hidden rounded-[20px] text-hd-ink">
      {/* Header */}
      <header class="flex shrink-0 items-center gap-2.5 px-4 pt-4 pb-2.5">
        <HellDiveMark
          size={22}
          state={
            props.snapshot.micActive
              ? "listening"
              : props.snapshot.statusTone === "error"
                ? "error"
                : props.snapshot.statusTone === "paused"
                  ? "paused"
                  : props.snapshot.statusTone === "active"
                    ? "working"
                    : "idle"
          }
          micLevel={props.snapshot.micLevel}
        />
        <div class="min-w-0 flex-1">
          <div class="flex items-center gap-2">
            <span class="text-[13.5px] font-semibold tracking-[-0.02em] text-hd-ink">
              HellDive
            </span>
            <span
              class="inline-flex items-center gap-1.5 rounded-full bg-white/[0.055] px-2 py-[2px] text-[10px] font-medium text-hd-ink2"
              aria-live="polite"
            >
              <StatusDot tone={props.snapshot.statusTone} />
              <span class="max-w-[96px] truncate">{props.snapshot.statusLabel}</span>
            </span>
          </div>
        </div>

        {/* Inline Live pill */}
        <button
          type="button"
          aria-pressed={props.snapshot.liveOn}
          disabled={Boolean(props.snapshot.liveDisabledReason)}
          title={
            props.snapshot.liveDisabledReason ??
            (props.snapshot.liveOn ? "Turn off Live mode" : "Talk while HellDive watches")
          }
          onClick={() => props.onToggleLive(!props.snapshot.liveOn)}
          class={`inline-flex h-[26px] items-center gap-1 rounded-full px-2.5 text-[10.5px] font-medium transition-colors cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed ${
            props.snapshot.liveOn
              ? "bg-hd-canopy/18 text-hd-canopy-hi ring-1 ring-hd-canopy/40"
              : "bg-white/[0.05] text-hd-ink2 hover:bg-white/[0.09] hover:text-hd-ink"
          }`}
        >
          <Radio class="h-[11px] w-[11px]" />
          <span>Live</span>
        </button>

        <button
          type="button"
          aria-label="History"
          title="History"
          onClick={() => {
            setPickerOpen(false);
            props.onOpenHistory();
          }}
          class="flex h-[28px] w-[28px] items-center justify-center rounded-full text-hd-ink3 hover:bg-white/[0.08] hover:text-hd-ink transition-colors cursor-pointer"
        >
          <Clock class="h-[14px] w-[14px]" />
        </button>
        <button
          type="button"
          aria-label="Settings"
          title="Settings"
          onClick={() => {
            setPickerOpen(false);
            props.onOpenSettings();
          }}
          class="flex h-[28px] w-[28px] items-center justify-center rounded-full text-hd-ink3 hover:bg-white/[0.08] hover:text-hd-ink transition-colors cursor-pointer"
        >
          <Settings class="h-[14px] w-[14px]" />
        </button>
      </header>

      {/* Hero Ask Command Bar */}
      <div class="shrink-0 px-4 pt-1">
        <form
          onSubmit={handleSubmit}
          class="hd-ask-bar flex h-[46px] items-center gap-2.5 rounded-[14px] pl-2 pr-2"
        >
          <button
            type="button"
            aria-label={props.snapshot.micActive ? "Stop listening" : "Talk"}
            title={`Hold ${props.snapshot.settings.pttShortcut} from any app`}
            onClick={props.onToggleMic}
            class={`relative flex h-[32px] w-[32px] shrink-0 items-center justify-center rounded-full transition-colors cursor-pointer ${
              props.snapshot.micActive
                ? "bg-hd-canopy text-[#04140a]"
                : "bg-hd-canopy/14 text-hd-canopy-hi hover:bg-hd-canopy/24"
            }`}
          >
            <Show when={props.snapshot.micActive}>
              <span
                class="pointer-events-none absolute inset-0 rounded-full border border-hd-canopy/70 animate-hd-ring"
                style={{ transform: `scale(${micScale()})` }}
              />
            </Show>
            <Mic class="h-[14px] w-[14px] stroke-[2.2]" />
          </button>

          <input
            type="text"
            aria-label="Ask HellDive to do something"
            value={prompt()}
            onInput={(e) => setPrompt(e.currentTarget.value)}
            placeholder={`Ask anything or hold ${props.snapshot.settings.pttShortcut}…`}
            class="min-w-0 flex-1 bg-transparent text-[12.5px] text-hd-ink placeholder:text-hd-ink3 focus:outline-none"
          />

          <Show
            when={prompt().trim().length > 0}
            fallback={
              <button
                type="button"
                onClick={() => props.onSubmit("scroll down", props.snapshot.mode)}
                class="shrink-0 rounded-[8px] bg-white/[0.055] px-2 py-1 text-[10px] font-medium text-hd-ink3 hover:bg-white/[0.1] hover:text-hd-ink2 transition-colors cursor-pointer"
                title="Instant zero-model command"
              >
                scroll down
              </button>
            }
          >
            <button
              type="submit"
              aria-label="Send task"
              class="flex h-[30px] w-[30px] shrink-0 items-center justify-center rounded-full bg-hd-canopy text-[#04140a] hover:bg-hd-canopy-hi transition-colors cursor-pointer"
            >
              <ArrowUp class="h-[14px] w-[14px] stroke-[2.5]" />
            </button>
          </Show>
        </form>
      </div>

      {/* Mode Selector */}
      <div class="shrink-0 px-4 pt-3 pb-1">
        <div
          role="tablist"
          aria-label="Execution mode"
          class="grid grid-cols-4 gap-1 rounded-[12px] bg-white/[0.04] p-1"
        >
          <For each={MODES}>
            {(m) => {
              const meta = MODE_META[m];
              const Icon = meta.icon;
              const disabled = () => m === "drive" && !props.snapshot.settings.driveAllowed;
              const active = () => props.snapshot.mode === m;
              return (
                <button
                  type="button"
                  role="tab"
                  aria-selected={active()}
                  disabled={disabled()}
                  title={
                    disabled() ? "Enable Allow Drive mode in Settings > Safety" : meta.note
                  }
                  onClick={() => props.onModeChange(m)}
                  class={`flex h-[32px] items-center justify-center gap-1 rounded-[9px] text-[10.5px] font-medium transition-all cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed ${
                    active()
                      ? "bg-white/[0.12] text-hd-ink font-semibold shadow-[inset_0_1px_0_rgba(255,255,255,0.12),0_2px_6px_rgba(0,0,0,0.28)]"
                      : "text-hd-ink3 hover:text-hd-ink2 hover:bg-white/[0.04]"
                  }`}
                >
                  <Icon
                    class={`h-[11.5px] w-[11.5px] shrink-0 ${
                      active() ? "text-hd-canopy-hi" : "opacity-75"
                    }`}
                  />
                  <span class="truncate">{meta.label}</span>
                </button>
              );
            }}
          </For>
        </div>
        <p class="mt-2 px-1 text-[11px] leading-snug text-hd-ink2">{activeModeNote()}</p>
      </div>

      {/* Scrollable middle section prevents clipping footer inside the 636 px expanded window */}
      <div class="min-h-0 flex-1 overflow-y-auto overflow-x-hidden">
      {/* Optional Answer / Problem Card */}
      <Show when={props.snapshot.answer}>
        {(ans) => (
          <div class="px-4 pt-3">
            <div class="rounded-[14px] bg-white/[0.045] p-3">
              <div class="mb-1.5 flex items-center justify-between gap-2">
                <span
                  class={`text-[10.5px] font-semibold uppercase tracking-[0.04em] ${
                    props.snapshot.answerIsProblem ? "text-[#fda4af]" : "text-hd-canopy-hi"
                  }`}
                >
                  {props.snapshot.answerIsProblem ? "What happened" : "Answer"}
                </span>
                <Show when={props.onDismissAnswer}>
                  <LinkButton onClick={props.onDismissAnswer}>Dismiss</LinkButton>
                </Show>
              </div>
              <p class="line-clamp-6 select-text text-[12px] leading-relaxed text-hd-ink">
                {ans()}
              </p>
              <div class="mt-2.5 flex items-center gap-1.5">
                <SecondaryButton
                  class="rounded-full bg-white/[0.07] border-transparent hover:bg-white/[0.12]"
                  onClick={() => handleCopyAnswer(ans())}
                >
                  {copiedAnswer() ? "Copied" : "Copy"}
                </SecondaryButton>
                <Show when={!props.snapshot.answerIsProblem}>
                  <SecondaryButton
                    class="rounded-full bg-hd-canopy/16 border-transparent text-hd-canopy-hi hover:bg-hd-canopy/24"
                    onClick={() => props.onSubmit(ans(), props.snapshot.mode)}
                  >
                    Insert
                  </SecondaryButton>
                </Show>
              </div>
            </div>
          </div>
        )}
      </Show>

      {/* Active Task Timeline */}
      <Show when={props.snapshot.activeTask}>
        {(task) => (
          <div class="px-4 pt-3">
            <div class="rounded-[14px] bg-white/[0.045] p-3">
              <div class="mb-2.5 flex items-center gap-2">
                <span class="min-w-0 flex-1 truncate text-[12.5px] font-semibold text-hd-ink">
                  {task().title}
                </span>
                <span class="shrink-0 text-[10.5px] tabular-nums text-hd-ink3">
                  {task().elapsedLabel}
                </span>
                <button
                  type="button"
                  onClick={props.onStop}
                  aria-label="Stop task"
                  class="inline-flex h-[24px] shrink-0 items-center gap-1.5 rounded-full bg-hd-cutaway/16 px-2.5 text-[10.5px] font-semibold text-[#fda4af] hover:bg-hd-cutaway/26 transition-colors cursor-pointer"
                >
                  <span class="h-[6px] w-[6px] rounded-[1.5px] bg-hd-cutaway" />
                  Stop
                </button>
              </div>

              <div class="relative">
                <span
                  class="pointer-events-none absolute bottom-[9px] left-[7px] top-[9px] w-px bg-white/[0.1]"
                  aria-hidden="true"
                />
                <div class="space-y-2">
                  <For each={task().steps}>
                    {(step) => (
                      <div class="relative flex items-center gap-2.5">
                        <StepGlyph
                          status={
                            step.status === "error"
                              ? "failed"
                              : step.status === "done"
                                ? "done"
                                : step.status === "active"
                                  ? "active"
                                  : "pending"
                          }
                        />
                        <span
                          class={`min-w-0 flex-1 truncate text-[11.5px] ${
                            step.status === "done"
                              ? "text-hd-ink2"
                              : step.status === "active"
                                ? "font-semibold text-hd-ink"
                                : step.status === "error"
                                  ? "text-[#fda4af]"
                                  : "text-hd-ink3"
                          }`}
                        >
                          {step.label}
                        </span>
                        <Show when={step.elapsedLabel}>
                          <span class="shrink-0 text-[10px] tabular-nums text-hd-ink3">
                            {step.elapsedLabel}
                          </span>
                        </Show>
                        <Show when={step.countdownS !== undefined}>
                          <span class="shrink-0 text-[10px] tabular-nums text-hd-hold">
                            {step.countdownS}s
                          </span>
                        </Show>
                      </div>
                    )}
                  </For>
                </div>
              </div>
            </div>
          </div>
        )}
      </Show>

      {/* Recent Runs */}
      <Show when={props.snapshot.history.length > 0}>
        <div class="px-4 pt-3">
          <div class="mb-1.5 flex items-center justify-between px-1">
            <span class="text-[10.5px] font-medium uppercase tracking-[0.04em] text-hd-ink3">
              Recent
            </span>
            <LinkButton onClick={props.onOpenHistory}>See all</LinkButton>
          </div>
          <div class="space-y-0.5">
            <For each={props.snapshot.history.slice(0, 3)}>
              {(item) => (
                <button
                  type="button"
                  onClick={props.onOpenHistory}
                  class="flex w-full items-center gap-2.5 rounded-[10px] px-2 py-1.5 text-left hover:bg-white/[0.06] transition-colors cursor-pointer"
                >
                  <StepGlyph status={item.status === "done" ? "done" : "failed"} />
                  <span class="min-w-0 flex-1 truncate text-[11.5px] text-hd-ink2">
                    {item.title}
                  </span>
                  <span class="shrink-0 text-[10.5px] tabular-nums text-hd-ink3">
                    {item.durationLabel}
                  </span>
                </button>
              )}
            </For>
          </div>
        </div>
      </Show>

      </div>

      {/* Bottom Dock Row */}
      <footer
        ref={(el) => {
          footerRef = el;
        }}
        class="relative mt-2 flex shrink-0 items-center justify-between gap-2 px-4 pt-2 pb-3.5 text-[10.5px] text-hd-ink3"
        onKeyDown={(e) => {
          if (e.key === "Escape" && pickerOpen()) {
            e.stopPropagation();
            setPickerOpen(false);
          }
        }}
      >
        <button
          type="button"
          aria-expanded={pickerOpen()}
          aria-haspopup="listbox"
          onClick={() => setPickerOpen((v) => !v)}
          class="inline-flex min-w-0 items-center gap-1.5 rounded-full bg-white/[0.05] px-2.5 py-1 text-[10.5px] font-medium text-hd-ink2 hover:bg-white/[0.09] hover:text-hd-ink transition-colors cursor-pointer"
          title="Switch between whole screen and Private mode"
        >
          <Show
            when={props.snapshot.targetApp}
            fallback={<Monitor class="h-[11.5px] w-[11.5px] shrink-0 text-hd-canopy-hi" />}
          >
            <Lock class="h-[11.5px] w-[11.5px] shrink-0 text-hd-hold" />
          </Show>
          <span class="truncate">
            {props.snapshot.targetApp
              ? selectedWindow()?.exe ?? props.snapshot.targetApp
              : "Whole screen"}
          </span>
          <ChevronDown class="h-3 w-3 shrink-0 opacity-70" />
        </button>

        <span class="shrink-0 text-[10px] text-hd-ink3">Esc×2 stops</span>

        <Show when={pickerOpen()}>
          <div
            role="listbox"
            aria-label="Capture target"
            class="absolute bottom-[46px] left-3 right-3 z-30 max-h-[210px] overflow-y-auto rounded-[14px] bg-[#17181d] p-1.5 shadow-[0_18px_40px_rgba(0,0,0,0.75),0_0_0_1px_rgba(255,255,255,0.1)]"
          >
            <button
              type="button"
              role="option"
              aria-selected={props.snapshot.targetApp === null}
              onClick={() => {
                props.onTargetChange(null);
                setPickerOpen(false);
              }}
              class={`flex w-full items-center justify-between rounded-[9px] px-2.5 py-2 text-[11.5px] cursor-pointer ${
                props.snapshot.targetApp === null
                  ? "bg-white/[0.1] text-hd-ink font-medium"
                  : "text-hd-ink2 hover:bg-white/[0.06] hover:text-hd-ink"
              }`}
            >
              <span>Whole screen</span>
              <span class="text-[10px] text-hd-ink3">default</span>
            </button>
            <For each={props.snapshot.windows}>
              {(win) => (
                <button
                  type="button"
                  role="option"
                  aria-selected={props.snapshot.targetApp === win.exe}
                  disabled={Boolean(win.blockedReason)}
                  title={win.blockedReason}
                  onClick={() => {
                    props.onTargetChange(win.exe);
                    setPickerOpen(false);
                  }}
                  class={`mt-0.5 flex w-full flex-col rounded-[9px] px-2.5 py-1.5 text-left transition-colors ${
                    win.blockedReason
                      ? "opacity-40 cursor-not-allowed"
                      : props.snapshot.targetApp === win.exe
                        ? "bg-white/[0.1] text-hd-ink cursor-pointer"
                        : "text-hd-ink2 hover:bg-white/[0.06] hover:text-hd-ink cursor-pointer"
                  }`}
                >
                  <div class="flex items-center justify-between gap-2 text-[11.5px] font-medium">
                    <span class="truncate">{win.exe}</span>
                    <Show when={win.elevated}>
                      <span class="text-[9px] text-hd-hold">ADMIN</span>
                    </Show>
                    <Show when={win.blockedReason}>
                      <span class="text-[9px] text-hd-cutaway">BLOCKED</span>
                    </Show>
                  </div>
                  <span class="truncate text-[10px] text-hd-ink3">{win.title}</span>
                </button>
              )}
            </For>
          </div>
        </Show>
      </footer>
    </div>
  );
}
