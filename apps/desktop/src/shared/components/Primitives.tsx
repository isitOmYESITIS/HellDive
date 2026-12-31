import { For, Show, createSignal, type JSX } from "solid-js";
import { Check, Minus, X } from "lucide-solid";
import type { AgentMode } from "../types";

export function Button(props: {
  variant?: "primary" | "secondary" | "ghost" | "danger";
  size?: "sm" | "md";
  disabled?: boolean;
  class?: string;
  onClick?: () => void;
  type?: "button" | "submit";
  title?: string;
  children: JSX.Element;
}) {
  const base =
    "inline-flex items-center justify-center gap-1.5 rounded-[6px] font-medium transition-colors duration-100 cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed select-none whitespace-nowrap focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-hd-canopy/70 focus-visible:ring-offset-1 focus-visible:ring-offset-hd-void";
  const sizes = () => (props.size === "sm" ? "h-[26px] px-2.5 text-[11px]" : "h-[30px] px-3.5 text-[12px]");
  const variants = () => {
    switch (props.variant ?? "secondary") {
      case "primary":
        return "bg-hd-canopy text-[#04140a] font-semibold hover:bg-hd-canopy-hi active:bg-hd-canopy-deep";
      case "danger":
        return "bg-hd-cutaway/14 text-[#fda4af] border border-hd-cutaway/30 hover:bg-hd-cutaway/22";
      case "ghost":
        return "text-hd-ink2 hover:text-hd-ink hover:bg-hd-hover";
      default:
        return "bg-hd-elevated text-hd-ink border border-[var(--hd-hairline-strong)] hover:bg-hd-hover shadow-[inset_0_1px_0_rgba(255,255,255,0.04)]";
    }
  };
  return (
    <button
      type={props.type ?? "button"}
      title={props.title}
      disabled={props.disabled}
      onClick={props.onClick}
      class={`${base} ${sizes()} ${variants()} ${props.class ?? ""}`}
    >
      {props.children}
    </button>
  );
}

export function SecondaryButton(props: {
  disabled?: boolean;
  class?: string;
  onClick?: () => void;
  title?: string;
  children: JSX.Element;
}) {
  return (
    <button
      type="button"
      title={props.title}
      disabled={props.disabled}
      onClick={props.onClick}
      class={`inline-flex h-[26px] items-center justify-center gap-1.5 rounded-[6px] border border-[var(--hd-hairline-strong)] bg-hd-elevated px-2.5 text-[11px] font-medium text-hd-ink transition-colors hover:bg-hd-hover disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer select-none whitespace-nowrap shadow-[inset_0_1px_0_rgba(255,255,255,0.04)] ${props.class ?? ""}`}
    >
      {props.children}
    </button>
  );
}

export function LinkButton(props: {
  disabled?: boolean;
  class?: string;
  onClick?: () => void;
  children: JSX.Element;
}) {
  return (
    <button
      type="button"
      disabled={props.disabled}
      onClick={props.onClick}
      class={`text-[11px] font-medium text-hd-ink2 hover:text-hd-canopy disabled:opacity-40 cursor-pointer select-none transition-colors ${props.class ?? ""}`}
    >
      {props.children}
    </button>
  );
}

export function IconButton(props: {
  label: string;
  onClick?: () => void;
  active?: boolean;
  class?: string;
  children: JSX.Element;
}) {
  return (
    <button
      type="button"
      aria-label={props.label}
      aria-pressed={props.active}
      title={props.label}
      onClick={props.onClick}
      class={`inline-flex h-6 w-6 items-center justify-center rounded-[5px] transition-colors cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-hd-canopy/70 ${
        props.active
          ? "bg-hd-elevated text-hd-canopy"
          : "text-hd-ink3 hover:text-hd-ink hover:bg-hd-hover"
      } ${props.class ?? ""}`}
    >
      {props.children}
    </button>
  );
}

export function Keycap(props: { children: JSX.Element; class?: string }) {
  return (
    <kbd
      class={`inline-flex items-center rounded-[5px] border border-[var(--hd-hairline-strong)] bg-hd-elevated px-[6px] py-[2px] text-[10px] font-medium text-hd-ink2 leading-none whitespace-nowrap shadow-[inset_0_-1px_0_rgba(0,0,0,0.45)] ${props.class ?? ""}`}
    >
      {props.children}
    </kbd>
  );
}

export function Kbd(props: { children: JSX.Element; class?: string }) {
  return <Keycap class={props.class}>{props.children}</Keycap>;
}

export function Badge(props: {
  tone?: "green" | "muted" | "warn" | "danger";
  children: JSX.Element;
  class?: string;
}) {
  const cls = () => {
    switch (props.tone ?? "green") {
      case "warn":
        return "bg-hd-hold/12 text-hd-hold border-hd-hold/25";
      case "danger":
        return "bg-hd-cutaway/12 text-[#fda4af] border-hd-cutaway/25";
      case "muted":
        return "bg-hd-elevated text-hd-ink2 border-[var(--hd-hairline)]";
      default:
        return "bg-hd-canopy/12 text-hd-canopy-hi border-hd-canopy/25";
    }
  };
  return (
    <span
      class={`inline-flex items-center gap-1 rounded-[4px] border px-1.5 py-[1px] text-[10px] font-medium leading-tight ${cls()} ${props.class ?? ""}`}
    >
      {props.children}
    </span>
  );
}

export function StatusDot(props: { tone: "ready" | "active" | "waiting" | "paused" | "error" }) {
  const color = () => {
    switch (props.tone) {
      case "waiting":
      case "paused":
        return "bg-hd-hold";
      case "error":
        return "bg-hd-cutaway";
      case "active":
        return "bg-hd-canopy";
      default:
        return "bg-hd-landed";
    }
  };
  return <span class={`inline-block h-[6px] w-[6px] rounded-full shrink-0 ${color()}`} />;
}

export function SectionHeader(props: { text: string; right?: JSX.Element; class?: string }) {
  return (
    <div class={`flex items-center justify-between gap-2 ${props.class ?? ""}`}>
      <span class="text-[10.5px] font-medium uppercase tracking-[0.04em] text-hd-ink3">
        {props.text}
      </span>
      {props.right}
    </div>
  );
}

export function Toggle(props: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label?: string;
  ariaLabel?: string;
  description?: string;
  disabled?: boolean;
  small?: boolean;
}) {
  const switchEl = () => (
    <button
      type="button"
      role="switch"
      aria-checked={props.checked}
      aria-label={props.ariaLabel || props.label || "Toggle"}
      disabled={props.disabled}
      onClick={() => props.onChange(!props.checked)}
      class={`relative inline-flex shrink-0 items-center rounded-full border transition-colors cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-hd-canopy/70 focus-visible:ring-offset-1 focus-visible:ring-offset-hd-void ${
        props.small ? "h-[18px] w-[32px]" : "h-[20px] w-[36px]"
      } ${
        props.checked
          ? "bg-hd-canopy border-hd-canopy"
          : "bg-hd-elevated border-[var(--hd-hairline-strong)]"
      }`}
    >
      <span
        class={`inline-block rounded-full transition-transform ${
          props.small ? "h-[12px] w-[12px]" : "h-[14px] w-[14px]"
        } ${
          props.checked
            ? props.small
              ? "translate-x-[16px] bg-[#04140a]"
              : "translate-x-[18px] bg-[#04140a]"
            : "translate-x-[2px] bg-hd-ink2"
        }`}
      />
    </button>
  );

  return (
    <Show when={props.label || props.description} fallback={switchEl()}>
      <div class="flex items-start justify-between gap-4 py-2.5">
        <div class="min-w-0">
          <Show when={props.label}>
            <div class="text-[12px] font-medium text-hd-ink leading-snug">{props.label}</div>
          </Show>
          <Show when={props.description}>
            <div class="mt-0.5 text-[11px] text-hd-ink3 leading-relaxed">{props.description}</div>
          </Show>
        </div>
        <div class="mt-0.5 shrink-0">{switchEl()}</div>
      </div>
    </Show>
  );
}

export function SegmentedControl<T extends string>(props: {
  options: Array<{ value: T; label: string; disabled?: boolean; title?: string }>;
  value: T;
  onChange: (next: T) => void;
  ariaLabel: string;
  compact?: boolean;
}) {
  const moveFocus = (currentIdx: number, delta: number, container: HTMLElement | null) => {
    const enabled = props.options
      .map((opt, idx) => ({ opt, idx }))
      .filter((entry) => !entry.opt.disabled);
    if (enabled.length === 0) return;
    const pos = Math.max(
      0,
      enabled.findIndex((entry) => entry.idx === currentIdx),
    );
    const next = enabled[(pos + delta + enabled.length) % enabled.length];
    props.onChange(next.opt.value);
    const buttons = container?.querySelectorAll<HTMLButtonElement>('[role="tab"]');
    buttons?.[next.idx]?.focus();
  };

  return (
    <div
      role="tablist"
      aria-label={props.ariaLabel}
      class="grid gap-[2px] rounded-[7px] border border-[var(--hd-hairline)] bg-hd-sunken p-[2px]"
      style={{ "grid-template-columns": `repeat(${props.options.length}, minmax(0, 1fr))` }}
    >
      <For each={props.options}>
        {(opt, idx) => {
          const active = () => props.value === opt.value;
          return (
            <button
              type="button"
              role="tab"
              tabIndex={active() ? 0 : -1}
              title={opt.title}
              aria-selected={active()}
              disabled={opt.disabled}
              onClick={() => props.onChange(opt.value)}
              onKeyDown={(e) => {
                if (e.key === "ArrowRight" || e.key === "ArrowDown") {
                  e.preventDefault();
                  moveFocus(idx(), 1, e.currentTarget.parentElement);
                } else if (e.key === "ArrowLeft" || e.key === "ArrowUp") {
                  e.preventDefault();
                  moveFocus(idx(), -1, e.currentTarget.parentElement);
                } else if (e.key === "Home") {
                  e.preventDefault();
                  const first = props.options.findIndex((o) => !o.disabled);
                  if (first >= 0) {
                    props.onChange(props.options[first].value);
                    e.currentTarget.parentElement
                      ?.querySelectorAll<HTMLButtonElement>('[role="tab"]')
                      ?.[first]?.focus();
                  }
                } else if (e.key === "End") {
                  e.preventDefault();
                  const last = [...props.options]
                    .map((o, i) => ({ o, i }))
                    .filter((x) => !x.o.disabled)
                    .pop();
                  if (last) {
                    props.onChange(last.o.value);
                    e.currentTarget.parentElement
                      ?.querySelectorAll<HTMLButtonElement>('[role="tab"]')
                      ?.[last.i]?.focus();
                  }
                }
              }}
              class={`flex items-center justify-center rounded-[5px] transition-colors cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed whitespace-nowrap focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-hd-canopy/70 ${
                props.compact ? "h-[24px] px-2 text-[10.5px]" : "h-[26px] px-2 text-[11px]"
              } ${
                active()
                  ? "bg-hd-elevated text-hd-ink font-semibold shadow-[inset_0_1px_0_rgba(255,255,255,0.06),0_1px_2px_rgba(0,0,0,0.4)]"
                  : "text-hd-ink3 font-medium hover:text-hd-ink2"
              }`}
            >
              {opt.label}
            </button>
          );
        }}
      </For>
    </div>
  );
}

export function ModeSegments(props: {
  mode: AgentMode;
  driveAllowed: boolean;
  onChange: (mode: AgentMode) => void;
}) {
  return (
    <SegmentedControl<AgentMode>
      ariaLabel="Input mode"
      value={props.mode}
      onChange={props.onChange}
      compact
      options={[
        { value: "dry-run", label: "Dry-run" },
        { value: "background", label: "Background" },
        {
          value: "drive",
          label: "Drive",
          disabled: !props.driveAllowed,
          title: props.driveAllowed ? undefined : "Enable Allow Drive mode in Settings > Safety",
        },
        { value: "guide", label: "Guide" },
      ]}
    />
  );
}

export function StepGlyph(props: { status: "done" | "active" | "pending" | "failed" }) {
  return (
    <Show
      when={props.status === "done"}
      fallback={
        <Show
          when={props.status === "active"}
          fallback={
            <Show
              when={props.status === "failed"}
              fallback={
                <span class="flex h-[15px] w-[15px] shrink-0 items-center justify-center rounded-full border border-[var(--hd-hairline-strong)] bg-hd-sunken" />
              }
            >
              <span class="flex h-[15px] w-[15px] shrink-0 items-center justify-center rounded-full bg-hd-cutaway/15 border border-hd-cutaway/45 text-hd-cutaway">
                <X class="h-[8px] w-[8px] stroke-[3]" />
              </span>
            </Show>
          }
        >
          <span class="flex h-[15px] w-[15px] shrink-0 items-center justify-center rounded-full border-[1.75px] border-hd-hold bg-hd-sunken" />
        </Show>
      }
    >
      <span class="flex h-[15px] w-[15px] shrink-0 items-center justify-center rounded-full bg-hd-canopy/15 border border-hd-canopy/40 text-hd-canopy">
        <Check class="h-[8px] w-[8px] stroke-[3]" />
      </span>
    </Show>
  );
}

export function TextField(props: {
  label?: string;
  value: string;
  onInput: (val: string) => void;
  placeholder?: string;
  type?: "text" | "password" | "number";
  mono?: boolean;
  hint?: string;
  class?: string;
}) {
  return (
    <label class={`block ${props.class ?? ""}`}>
      <Show when={props.label}>
        <span class="mb-1 block text-[11px] font-medium text-hd-ink2">{props.label}</span>
      </Show>
      <input
        type={props.type ?? "text"}
        value={props.value}
        placeholder={props.placeholder}
        onInput={(e) => props.onInput(e.currentTarget.value)}
        class={`h-[30px] w-full rounded-[6px] border border-[var(--hd-hairline-strong)] bg-hd-void px-2.5 text-[11.5px] text-hd-ink placeholder:text-hd-ink3 focus:border-hd-canopy focus:outline-none transition-colors`}
      />
      <Show when={props.hint}>
        <span class="mt-1 block text-[10.5px] text-hd-ink3">{props.hint}</span>
      </Show>
    </label>
  );
}

export function SelectField<T extends string>(props: {
  label?: string;
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (next: T) => void;
  class?: string;
}) {
  return (
    <label class={`block ${props.class ?? ""}`}>
      <Show when={props.label}>
        <span class="mb-1 block text-[11px] font-medium text-hd-ink2">{props.label}</span>
      </Show>
      <select
        value={props.value}
        onChange={(e) => props.onChange(e.currentTarget.value as T)}
        class="h-[30px] w-full rounded-[6px] border border-[var(--hd-hairline-strong)] bg-hd-elevated px-2 text-[11.5px] font-medium text-hd-ink focus:border-hd-canopy focus:outline-none cursor-pointer transition-colors"
      >
        <For each={props.options}>
          {(opt) => (
            <option value={opt.value} class="bg-hd-surface text-hd-ink">
              {opt.label}
            </option>
          )}
        </For>
      </select>
    </label>
  );
}

export function Stepper(props: {
  value: number;
  min: number;
  max: number;
  suffix?: string;
  onChange: (next: number) => void;
}) {
  return (
    <div class="inline-flex items-center gap-0.5 rounded-[6px] border border-[var(--hd-hairline-strong)] bg-hd-void p-0.5">
      <button
        type="button"
        aria-label="Decrease"
        disabled={props.value <= props.min}
        onClick={() => props.onChange(Math.max(props.min, props.value - 1))}
        class="flex h-[22px] w-[22px] items-center justify-center rounded-[4px] text-hd-ink2 hover:bg-hd-hover hover:text-hd-ink disabled:opacity-35 cursor-pointer"
      >
        <Minus class="h-3 w-3" />
      </button>
      <span class="min-w-[36px] text-center text-[11.5px] tabular-nums text-hd-ink">
        {props.value}
        {props.suffix ?? ""}
      </span>
      <button
        type="button"
        aria-label="Increase"
        disabled={props.value >= props.max}
        onClick={() => props.onChange(Math.min(props.max, props.value + 1))}
        class="flex h-[22px] w-[22px] items-center justify-center rounded-[4px] text-hd-ink2 hover:bg-hd-hover hover:text-hd-ink disabled:opacity-35 cursor-pointer"
      >
        +
      </button>
    </div>
  );
}

export function ShortcutRecorder(props: { value: string; onChange: (next: string) => void }) {
  const [recording, setRecording] = createSignal(false);

  const handleKeyDown = (e: KeyboardEvent) => {
    if (!recording()) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      setRecording(false);
      return;
    }
    const parts: string[] = [];
    if (e.ctrlKey) parts.push("Ctrl");
    if (e.shiftKey) parts.push("Shift");
    if (e.altKey) parts.push("Alt");
    if (e.metaKey) parts.push("Win");
    const key = e.key === " " ? "Space" : e.key.length === 1 ? e.key.toUpperCase() : e.key;
    if (!["Control", "Shift", "Alt", "Meta"].includes(e.key)) {
      parts.push(key);
      props.onChange(parts.join("+"));
      setRecording(false);
    }
  };

  return (
    <button
      type="button"
      aria-pressed={recording()}
      aria-label={`Record shortcut, currently ${props.value}`}
      onClick={() => setRecording((v) => !v)}
      onKeyDown={handleKeyDown}
      onBlur={() => setRecording(false)}
      class={`inline-flex h-[26px] items-center rounded-[6px] border px-2.5 text-[11px] transition-colors cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-hd-canopy/70 ${
        recording()
          ? "border-hd-canopy bg-hd-canopy/15 text-hd-ink"
          : "border-[var(--hd-hairline-strong)] bg-hd-elevated text-hd-ink hover:border-white/25"
      }`}
    >
      {recording() ? "Press shortcut…" : props.value}
    </button>
  );
}
