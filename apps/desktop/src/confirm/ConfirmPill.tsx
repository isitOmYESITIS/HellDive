import { createEffect, createSignal, onCleanup } from "solid-js";
import type { ConfirmPrompt } from "../shared/types";

/**
 * Floating confirmation capsule (WS_EX_NOACTIVATE — never steals focus).
 * 350 ms anti-type-ahead arming delay; zero Enter-to-approve shortcut.
 */
export function ConfirmPill(props: {
  prompt: ConfirmPrompt;
  onReply: (confirmId: string, approved: boolean) => void;
}) {
  const [armed, setArmed] = createSignal(false);

  createEffect(() => {
    void props.prompt.confirmId;
    setArmed(false);
    const t = setTimeout(() => setArmed(true), 350);
    onCleanup(() => clearTimeout(t));
  });

  const radius = 9;
  const circumference = 2 * Math.PI * radius;
  const remaining = () => Math.max(0, props.prompt.countdownS);
  const progress = () =>
    Math.max(0, Math.min(1, remaining() / Math.max(1, props.prompt.totalS)));
  const dashOffset = () => circumference * (1 - progress());
  const urgent = () => remaining() <= 10;

  return (
    <div
      role="alertdialog"
      aria-live="assertive"
      aria-atomic="true"
      aria-label={`Confirm action: ${props.prompt.summary}, cancels in ${remaining()} seconds`}
      title={props.prompt.alwaysAsk ? "Always asks before running" : props.prompt.detail}
      class="hd-floating-surface inline-flex h-[34px] max-w-[460px] items-center gap-[8px] rounded-full pl-[6px] pr-[5px] text-hd-ink animate-hd-fade-up select-none"
    >
      <div class="relative flex h-[22px] w-[22px] shrink-0 items-center justify-center">
        <svg viewBox="0 0 24 24" class="h-[22px] w-[22px] -rotate-90">
          <circle
            cx="12"
            cy="12"
            r={radius}
            fill="rgba(10, 10, 11, 0.78)"
            stroke="rgba(255, 255, 255, 0.12)"
            stroke-width="1.8"
          />
          <circle
            cx="12"
            cy="12"
            r={radius}
            fill="none"
            stroke={urgent() ? "#e5484d" : "#b5d645"}
            stroke-width="1.8"
            stroke-linecap="round"
            stroke-dasharray={`${circumference}`}
            stroke-dashoffset={`${dashOffset()}`}
            class="transition-[stroke-dashoffset] duration-300"
          />
        </svg>
        <span class="absolute text-[9px] font-bold tabular-nums text-hd-ink">
          {remaining()}
        </span>
      </div>

      <span class="truncate text-[11.5px] font-semibold text-hd-ink">
        {props.prompt.summary}
      </span>
      <span class="shrink-0 text-[10.5px] tabular-nums text-hd-ink3">
        in {remaining()} s
      </span>

      <span class="h-[16px] w-px shrink-0 bg-[var(--hd-hairline-strong)]" aria-hidden="true" />

      <button
        type="button"
        disabled={!armed() || remaining() <= 0}
        onClick={() => props.onReply(props.prompt.confirmId, false)}
        class="h-[24px] shrink-0 rounded-full bg-hd-elevated px-[11px] text-[11px] font-medium text-hd-ink hover:bg-hd-hover disabled:opacity-40 cursor-pointer disabled:cursor-not-allowed transition-colors"
      >
        Cancel
      </button>
      <button
        type="button"
        disabled={!armed() || remaining() <= 0}
        onClick={() => props.onReply(props.prompt.confirmId, true)}
        class="h-[24px] shrink-0 rounded-full border border-hd-canopy/35 bg-hd-canopy/14 px-[11px] text-[11px] font-semibold text-hd-canopy-hi hover:bg-hd-canopy/22 disabled:opacity-40 cursor-pointer disabled:cursor-not-allowed transition-colors"
      >
        Now
      </button>
    </div>
  );
}
