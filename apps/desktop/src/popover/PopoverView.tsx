import { For, Show, createSignal } from "solid-js";
import { ChevronDown, Mic, Settings } from "lucide-solid";
import type { AgentMode, TargetWindow, UiSnapshot } from "../shared/types";
import { HellDiveMark } from "../shared/components/HellDiveMark";
import {
  Keycap,
  LinkButton,
  ModeSegments,
  SecondaryButton,
  SectionHeader,
  StatusDot,
  StepGlyph,
  Toggle,
} from "../shared/components/Primitives";

const MODE_NOTE: Record<AgentMode, string> = {
  "dry-run": "Plans and shows targets. Clicks or types nothing.",
  background: "Works inside the target app. Your pointer stays put.",
  drive: "Uses your real mouse and keyboard. Move to take over.",
  guide: "Explains and draws on screen. Never clicks or types.",
};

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

  return (
    <div class="hd-popover-shell flex w-[368px] flex-col overflow-hidden rounded-[12px] text-hd-ink">
      {/* Header */}
      <header class="flex items-center gap-2 px-[14px] pt-[12px] pb-[10px]">
        <HellDiveMark size={16} state={props.snapshot.micActive ? "listening" : "idle"} />
        <span class="text-[12.5px] font-semibold tracking-[-0.02em] text-hd-ink">HellDive</span>
        <div class="ml-auto flex items-center gap-[6px]" aria-live="polite">
          <StatusDot tone={props.snapshot.statusTone} />
          <span class="max-w-[130px] truncate text-[10.5px] text-hd-ink2">
            {props.snapshot.statusLabel}
          </span>
        </div>
        <button
          type="button"
          aria-label="Settings"
          title="Settings"
          onClick={props.onOpenSettings}
          class="flex h-[22px] w-[22px] items-center justify-center rounded-[5px] text-hd-ink3 hover:bg-hd-hover hover:text-hd-ink transition-colors cursor-pointer"
        >
          <Settings class="h-[13px] w-[13px]" />
        </button>
      </header>

      {/* Ask field */}
      <div class="px-[14px]">
        <form
          onSubmit={handleSubmit}
          class="flex h-[38px] items-center gap-[8px] rounded-[7px] border border-[var(--hd-hairline-strong)] bg-hd-sunken pl-[6px] pr-[7px] transition-colors focus-within:border-hd-canopy"
        >
          <button
            type="button"
            aria-label={props.snapshot.micActive ? "Stop listening" : "Talk"}
            title={`Talk: hold ${props.snapshot.settings.pttShortcut}`}
            onClick={props.onToggleMic}
            class={`relative flex h-[26px] w-[26px] shrink-0 items-center justify-center rounded-full border transition-colors cursor-pointer ${
              props.snapshot.micActive
                ? "border-transparent bg-hd-canopy text-[#04140a]"
                : "border-hd-canopy/70 bg-transparent text-hd-canopy hover:bg-hd-canopy/10"
            }`}
          >
            <Show when={props.snapshot.micActive}>
              <span class="absolute inset-0 rounded-full border border-hd-canopy/60 animate-hd-ring" />
            </Show>
            <Mic class="h-[11.5px] w-[11.5px] stroke-[2.2]" />
          </button>

          <input
            type="text"
            aria-label="Ask HellDive to do something"
            value={prompt()}
            onInput={(e) => setPrompt(e.currentTarget.value)}
            placeholder="Ask HellDive to do something"
            class="min-w-0 flex-1 bg-transparent text-[11.5px] text-hd-ink placeholder:text-hd-ink3 focus:outline-none"
          />

          <Show
            when={prompt().trim().length === 0}
            fallback={
              <button
                type="submit"
                class="rounded-[5px] bg-hd-canopy px-2 py-[3px] text-[10.5px] font-semibold text-[#04140a] hover:bg-hd-canopy-hi cursor-pointer"
              >
                Run
              </button>
            }
          >
            <Keycap>{props.snapshot.settings.pttShortcut}</Keycap>
          </Show>
        </form>

        {/* Quiet talk hint + instant trigger */}
        <div class="mt-[6px] flex items-center justify-between gap-2 text-[10px] text-hd-ink3">
          <span class="truncate">Hold {props.snapshot.settings.pttShortcut} from any app</span>
          <button
            type="button"
            onClick={() => props.onSubmit("scroll down", props.snapshot.mode)}
            class="shrink-0 text-hd-ink3 hover:text-hd-ink2 transition-colors cursor-pointer"
            title="Instant commands need no model call"
          >
            “scroll down”
          </button>
        </div>
      </div>

      {/* Modes + inline Live toggle */}
      <div class="px-[14px] pt-[12px] pb-[12px]">
        <ModeSegments
          mode={props.snapshot.mode}
          driveAllowed={props.snapshot.settings.driveAllowed}
          onChange={props.onModeChange}
        />
        <p class="mt-[7px] text-[10.5px] leading-relaxed text-hd-ink2">
          {isDemo() && props.snapshot.mode !== "guide"
            ? "Demo model plans and clicks nothing."
            : MODE_NOTE[props.snapshot.mode]}
        </p>

        <div class="mt-[10px] flex items-center justify-between gap-3 border-t border-[var(--hd-hairline)] pt-[9px]">
          <div class="min-w-0">
            <div class="flex items-center gap-[6px]">
              <span
                class={`h-[5px] w-[5px] rounded-full ${
                  props.snapshot.liveOn ? "bg-hd-canopy" : "bg-hd-ink3"
                }`}
              />
              <span class="text-[11px] font-medium text-hd-ink">Live</span>
            </div>
            <p class="truncate pl-[11px] text-[10px] text-hd-ink3">
              {props.snapshot.liveDisabledReason ??
                (props.snapshot.liveOn ? "Listening and watching" : "Talk while it watches")}
            </p>
          </div>
          <Toggle
            small
            checked={props.snapshot.liveOn}
            disabled={Boolean(props.snapshot.liveDisabledReason)}
            onChange={props.onToggleLive}
            ariaLabel="Toggle Live mode"
          />
        </div>
      </div>

      {/* Optional Answer card */}
      <Show when={props.snapshot.answer}>
        {(ans) => (
          <>
            <div class="h-px bg-[var(--hd-hairline)]" />
            <div class="p-[14px]">
              <div class="rounded-[8px] border border-[var(--hd-hairline)] bg-hd-sunken p-[10px]">
                <SectionHeader
                  text={props.snapshot.answerIsProblem ? "What happened" : "Answer"}
                  right={
                    <Show when={props.onDismissAnswer}>
                      <LinkButton onClick={props.onDismissAnswer}>Dismiss</LinkButton>
                    </Show>
                  }
                  class="mb-[6px]"
                />
                <p class="line-clamp-6 select-text text-[11.5px] leading-relaxed text-hd-ink">
                  {ans()}
                </p>
                <div class="mt-[8px] flex items-center gap-[6px]">
                  <SecondaryButton onClick={() => navigator.clipboard?.writeText(ans()).catch(() => {})}>
                    Copy
                  </SecondaryButton>
                  <Show
                    when={!props.snapshot.answerIsProblem}
                    fallback={<SecondaryButton>Copy report</SecondaryButton>}
                  >
                    <SecondaryButton onClick={() => props.onSubmit(ans(), props.snapshot.mode)}>
                      Insert
                    </SecondaryButton>
                  </Show>
                </div>
              </div>
            </div>
          </>
        )}
      </Show>

      {/* Now card */}
      <Show when={props.snapshot.activeTask}>
        {(task) => (
          <>
            <div class="h-px bg-[var(--hd-hairline)]" />
            <div class="p-[14px]">
              <SectionHeader text="Now" class="mb-[8px]" />
              <div class="rounded-[8px] border border-[var(--hd-hairline)] bg-hd-sunken p-[10px]">
                <div class="mb-[10px] flex items-center gap-2">
                  <span class="min-w-0 flex-1 truncate text-[12px] font-semibold text-hd-ink">
                    {task().title}
                  </span>
                  <span class="shrink-0 text-[10.5px] tabular-nums text-hd-ink3">
                    {task().elapsedLabel}
                  </span>
                  <button
                    type="button"
                    onClick={props.onStop}
                    aria-label="Stop task"
                    class="inline-flex h-[21px] shrink-0 items-center gap-[5px] rounded-[5px] border border-[var(--hd-hairline-strong)] bg-hd-elevated px-[7px] text-[10px] font-semibold text-hd-ink hover:bg-hd-hover transition-colors cursor-pointer"
                  >
                    <span class="h-[6px] w-[6px] rounded-[1px] bg-hd-cutaway" />
                    Stop
                  </button>
                </div>

                <div class="relative">
                  <span
                    class="pointer-events-none absolute bottom-[9px] left-[7px] top-[9px] w-px bg-[var(--hd-hairline-strong)]"
                    aria-hidden="true"
                  />
                  <div class="space-y-[8px]">
                    <For each={task().steps}>
                      {(step) => (
                        <div class="relative flex items-center gap-[9px]">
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
                            class={`min-w-0 flex-1 truncate text-[11px] ${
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
                              in {step.countdownS} s
                            </span>
                          </Show>
                        </div>
                      )}
                    </For>
                  </div>
                </div>
              </div>
            </div>
          </>
        )}
      </Show>

      {/* Recent */}
      <div class="h-px bg-[var(--hd-hairline)]" />
      <div class="px-[14px] py-[10px]">
        <SectionHeader
          text="Recent"
          right={<LinkButton onClick={props.onOpenHistory}>History →</LinkButton>}
          class="mb-[5px]"
        />
        <div class="space-y-[2px]">
          <For each={props.snapshot.history.slice(0, 3)}>
            {(item) => (
              <button
                type="button"
                onClick={props.onOpenHistory}
                class="flex w-full items-center gap-2 rounded-[5px] px-1 py-[4px] text-left hover:bg-hd-hover transition-colors cursor-pointer"
              >
                <StepGlyph status={item.status === "done" ? "done" : "failed"} />
                <span class="min-w-0 flex-1 truncate text-[11px] text-hd-ink2">{item.title}</span>
                <span class="shrink-0 text-[10px] tabular-nums text-hd-ink3">
                  {item.durationLabel}
                </span>
              </button>
            )}
          </For>
        </div>
      </div>

      {/* Footer with Private app switcher + Esc hint */}
      <div class="h-px bg-[var(--hd-hairline)]" />
      <footer
        class="relative flex items-center justify-between gap-2 px-[14px] py-[8px] text-[10px] text-hd-ink3"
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
          class="flex min-w-0 items-center gap-1 hover:text-hd-ink2 transition-colors cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-hd-canopy/70 rounded-[4px]"
          title="Switch between whole screen and Private mode"
        >
          <span class="h-[5px] w-[5px] shrink-0 rounded-full bg-hd-canopy" />
          <span class="truncate">
            {props.snapshot.targetApp
              ? selectedWindow()?.exe ?? props.snapshot.targetApp
              : "Whole screen"}
          </span>
          <ChevronDown class="h-3 w-3 shrink-0 opacity-70" />
        </button>

        <span class="shrink-0">Esc×2 stops · 0.1.0</span>

        <Show when={pickerOpen()}>
          <div
            role="listbox"
            aria-label="Capture target"
            class="absolute bottom-[32px] left-[10px] right-[10px] z-30 max-h-[200px] overflow-y-auto rounded-[8px] border border-[var(--hd-hairline-strong)] bg-hd-void p-1 shadow-2xl"
          >
            <button
              type="button"
              role="option"
              aria-selected={props.snapshot.targetApp === null}
              onClick={() => {
                props.onTargetChange(null);
                setPickerOpen(false);
              }}
              class={`flex w-full items-center justify-between rounded-[5px] px-2.5 py-1.5 text-[11px] cursor-pointer ${
                props.snapshot.targetApp === null
                  ? "bg-hd-elevated text-hd-ink"
                  : "text-hd-ink2 hover:bg-hd-hover hover:text-hd-ink"
              }`}
            >
              <span>Whole screen</span>
              <span class="text-[9.5px] text-hd-ink3">default</span>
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
                  class={`mt-0.5 flex w-full flex-col rounded-[5px] px-2.5 py-1.5 text-left transition-colors ${
                    win.blockedReason
                      ? "opacity-40 cursor-not-allowed"
                      : props.snapshot.targetApp === win.exe
                        ? "bg-hd-elevated text-hd-ink cursor-pointer"
                        : "text-hd-ink2 hover:bg-hd-hover hover:text-hd-ink cursor-pointer"
                  }`}
                >
                  <div class="flex items-center justify-between gap-2 text-[11px] font-medium">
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
