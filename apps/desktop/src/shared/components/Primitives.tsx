import { For, Show, createSignal, type JSX } from "solid-js";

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
    "inline-flex items-center justify-center gap-1.5 rounded-lg font-medium transition-all duration-150 cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed select-none";
  const sizes = () => (props.size === "sm" ? "px-2.5 py-1.5 text-xs" : "px-3.5 py-2 text-[13px]");
  const variants = () => {
    switch (props.variant ?? "secondary") {
      case "primary":
        return "bg-hd-green-500 text-hd-void font-semibold hover:bg-hd-green-400 active:bg-hd-green-600 shadow-[0_0_20px_rgba(16,185,129,0.28)]";
      case "danger":
        return "bg-hd-danger/15 text-[#fecdd3] border border-hd-danger/35 hover:bg-hd-danger/25";
      case "ghost":
        return "text-hd-sage hover:text-hd-green-100 hover:bg-hd-green-500/10";
      default:
        return "bg-hd-elevated text-hd-green-100 border border-[var(--hd-border)] hover:bg-hd-hover hover:border-[var(--hd-border-strong)]";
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
      title={props.label}
      onClick={props.onClick}
      class={`inline-flex h-7 w-7 items-center justify-center rounded-lg border transition-all cursor-pointer ${
        props.active
          ? "bg-hd-green-500/20 border-hd-green-400/45 text-hd-green-300"
          : "bg-transparent border-transparent text-hd-sage hover:text-hd-green-200 hover:bg-hd-green-500/10 hover:border-[var(--hd-border)]"
      } ${props.class ?? ""}`}
    >
      {props.children}
    </button>
  );
}

export function Kbd(props: { children: JSX.Element; class?: string }) {
  return (
    <kbd
      class={`inline-flex items-center rounded-md border border-[var(--hd-border-strong)] bg-hd-black/90 px-1.5 py-0.5 font-mono text-[10px] font-medium text-hd-green-300 tracking-tight ${props.class ?? ""}`}
    >
      {props.children}
    </kbd>
  );
}

export function Badge(props: {
  tone?: "green" | "muted" | "warn" | "danger";
  children: JSX.Element;
  class?: string;
}) {
  const cls = () => {
    switch (props.tone ?? "green") {
      case "warn":
        return "bg-hd-amber/12 text-hd-warn border-hd-amber/30";
      case "danger":
        return "bg-hd-danger/12 text-[#fecdd3] border-hd-danger/35";
      case "muted":
        return "bg-hd-surface text-hd-sage border-[var(--hd-border)]";
      default:
        return "bg-hd-green-950/90 text-hd-green-300 border-hd-green-500/30";
    }
  };
  return (
    <span
      class={`inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-medium ${cls()} ${props.class ?? ""}`}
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
        return "bg-hd-amber";
      case "error":
        return "bg-hd-danger";
      case "active":
        return "bg-hd-lime animate-hd-breathe";
      default:
        return "bg-hd-green-400";
    }
  };
  return <span class={`inline-block h-2 w-2 rounded-full shrink-0 ${color()}`} />;
}

export function Toggle(props: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
  description?: string;
  disabled?: boolean;
}) {
  return (
    <div class="flex items-start justify-between gap-4 py-2.5">
      <div class="min-w-0">
        <div class="text-[13px] font-medium text-hd-green-50">{props.label}</div>
        <Show when={props.description}>
          <div class="mt-0.5 text-xs text-hd-sage leading-relaxed">{props.description}</div>
        </Show>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={props.checked}
        aria-label={props.label}
        disabled={props.disabled}
        onClick={() => props.onChange(!props.checked)}
        class={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition-all cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed mt-0.5 ${
          props.checked
            ? "bg-hd-green-500 border-hd-green-400/70 shadow-[0_0_12px_rgba(16,185,129,0.35)]"
            : "bg-hd-black border-[var(--hd-border-strong)]"
        }`}
      >
        <span
          class={`inline-block h-3.5 w-3.5 rounded-full transition-transform ${
            props.checked ? "translate-x-[18px] bg-hd-void" : "translate-x-[2px] bg-hd-muted"
          }`}
        />
      </button>
    </div>
  );
}

export function SegmentedControl<T extends string>(props: {
  options: Array<{ value: T; label: string; badge?: string; disabled?: boolean }>;
  value: T;
  onChange: (next: T) => void;
  ariaLabel: string;
}) {
  return (
    <div
      role="tablist"
      aria-label={props.ariaLabel}
      class="grid gap-1 rounded-xl border border-[var(--hd-border)] bg-hd-black/90 p-1"
      style={{ "grid-template-columns": `repeat(${props.options.length}, minmax(0, 1fr))` }}
    >
      <For each={props.options}>
        {(opt) => {
          const active = () => props.value === opt.value;
          return (
            <button
              type="button"
              role="tab"
              aria-selected={active()}
              disabled={opt.disabled}
              onClick={() => props.onChange(opt.value)}
              class={`relative flex items-center justify-center gap-1 rounded-lg px-2 py-1.5 text-xs font-medium transition-all cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed ${
                active()
                  ? "bg-hd-green-500/18 text-hd-green-100 border border-hd-green-400/35 shadow-[inset_0_1px_0_rgba(167,243,208,0.12)]"
                  : "text-hd-sage border border-transparent hover:text-hd-green-200 hover:bg-hd-green-500/8"
              }`}
            >
              <span>{opt.label}</span>
              <Show when={opt.badge}>
                <span class="text-[9px] font-mono uppercase text-hd-green-400/90">{opt.badge}</span>
              </Show>
            </button>
          );
        }}
      </For>
    </div>
  );
}

export function SectionCard(props: {
  title?: string;
  subtitle?: string;
  right?: JSX.Element;
  class?: string;
  children: JSX.Element;
}) {
  return (
    <section class={`hd-card rounded-xl p-4 ${props.class ?? ""}`}>
      <Show when={props.title || props.right}>
        <div class="mb-3 flex items-start justify-between gap-3">
          <div>
            <Show when={props.title}>
              <h3 class="text-[13px] font-semibold text-hd-green-100">{props.title}</h3>
            </Show>
            <Show when={props.subtitle}>
              <p class="mt-0.5 text-xs text-hd-sage">{props.subtitle}</p>
            </Show>
          </div>
          {props.right}
        </div>
      </Show>
      {props.children}
    </section>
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
}) {
  return (
    <label class="block">
      <Show when={props.label}>
        <span class="mb-1.5 block text-xs font-medium text-hd-green-200">{props.label}</span>
      </Show>
      <input
        type={props.type ?? "text"}
        value={props.value}
        placeholder={props.placeholder}
        onInput={(e) => props.onInput(e.currentTarget.value)}
        class={`w-full rounded-lg border border-[var(--hd-border)] bg-hd-black/90 px-3 py-2 text-[13px] text-hd-green-50 placeholder:text-hd-dim focus:border-hd-green-400/60 focus:outline-none focus:ring-2 focus:ring-hd-green-500/20 ${
          props.mono ? "font-mono text-xs" : ""
        }`}
      />
      <Show when={props.hint}>
        <span class="mt-1 block text-[11px] text-hd-sage">{props.hint}</span>
      </Show>
    </label>
  );
}

export function SelectField<T extends string>(props: {
  label?: string;
  value: T;
  options: Array<{ value: T; label: string }>;
  onChange: (next: T) => void;
}) {
  return (
    <label class="block">
      <Show when={props.label}>
        <span class="mb-1.5 block text-xs font-medium text-hd-green-200">{props.label}</span>
      </Show>
      <select
        value={props.value}
        onChange={(e) => props.onChange(e.currentTarget.value as T)}
        class="w-full rounded-lg border border-[var(--hd-border)] bg-hd-black/90 px-3 py-2 text-[13px] text-hd-green-50 focus:border-hd-green-400/60 focus:outline-none focus:ring-2 focus:ring-hd-green-500/20 cursor-pointer"
      >
        <For each={props.options}>
          {(opt) => (
            <option value={opt.value} class="bg-hd-base text-hd-green-50">
              {opt.label}
            </option>
          )}
        </For>
      </select>
    </label>
  );
}

export function ShortcutRecorder(props: { value: string; onChange: (next: string) => void }) {
  const [recording, setRecording] = createSignal(false);

  const handleKeyDown = (e: KeyboardEvent) => {
    if (!recording()) return;
    e.preventDefault();
    e.stopPropagation();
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
      onClick={() => setRecording((v) => !v)}
      onKeyDown={handleKeyDown}
      onBlur={() => setRecording(false)}
      class={`inline-flex items-center gap-2 rounded-lg border px-3 py-1.5 font-mono text-xs transition-all cursor-pointer ${
        recording()
          ? "border-hd-green-400 bg-hd-green-500/15 text-hd-bright shadow-[0_0_16px_rgba(34,197,94,0.28)]"
          : "border-[var(--hd-border-strong)] bg-hd-black text-hd-green-300 hover:border-hd-green-400/50"
      }`}
    >
      {recording() ? "Press shortcut…" : props.value}
    </button>
  );
}
