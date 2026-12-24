import { Show, createEffect, createSignal, onCleanup } from "solid-js";
import { ShieldAlert } from "lucide-solid";
import type { ConfirmPrompt } from "../shared/types";

/**
 * Floating confirmation pill (WS_EX_NOACTIVATE — never steals focus).
 * Includes a 350 ms anti-type-ahead arming delay so keys or stray clicks
 * happening right before the pill appears can NEVER accidentally approve an action.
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

  const radius = 14;
  const circumference = 2 * Math.PI * radius;
  const progress = () =>
    Math.max(0, Math.min(1, props.prompt.countdownS / Math.max(1, props.prompt.totalS)));
  const dashOffset = () => circumference * (1 - progress());

  return (
    <div
      role="alertdialog"
      aria-label={`Confirm action: ${props.prompt.summary}`}
      class="hd-panel flex max-w-[520px] items-center gap-3.5 rounded-full py-2 pl-2.5 pr-2 text-hd-green-50 animate-hd-fade-up"
    >
      {/* Circular countdown ring */}
      <div class="relative flex h-9 w-9 shrink-0 items-center justify-center">
        <svg viewBox="0 0 36 36" class="h-9 w-9 -rotate-90">
          <circle
            cx="18"
            cy="18"
            r={radius}
            fill="rgba(2, 5, 3, 0.9)"
            stroke="rgba(52, 211, 153, 0.16)"
            stroke-width="2.6"
          />
          <circle
            cx="18"
            cy="18"
            r={radius}
            fill="none"
            stroke={props.prompt.countdownS <= 10 ? "#f43f5e" : "#eab308"}
            stroke-width="2.6"
            stroke-linecap="round"
            stroke-dasharray={`${circumference}`}
            stroke-dashoffset={`${dashOffset()}`}
            class="transition-[stroke-dashoffset] duration-300"
          />
        </svg>
        <span class="absolute font-mono text-[11px] font-bold text-hd-green-50">
          {props.prompt.countdownS}
        </span>
      </div>

      {/* Summary */}
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-1.5 text-[13px] font-semibold text-hd-green-50">
          <span class="truncate">{props.prompt.summary}</span>
          <span class="font-mono text-[11px] font-normal text-hd-muted shrink-0">
            in {props.prompt.countdownS} s
          </span>
        </div>
        <Show when={props.prompt.alwaysAsk || props.prompt.detail}>
          <div class="mt-0.5 flex items-center gap-1.5 text-[10.5px] text-hd-sage truncate">
            <Show when={props.prompt.alwaysAsk}>
              <span class="inline-flex items-center gap-1 text-hd-warn shrink-0">
                <ShieldAlert class="h-3 w-3" /> Always ask
              </span>
            </Show>
            <Show when={props.prompt.detail}>
              <span class="truncate">{props.prompt.detail}</span>
            </Show>
          </div>
        </Show>
      </div>

      {/* Divider + buttons */}
      <div class="h-6 w-px bg-[var(--hd-border)]" />
      <div class="flex items-center gap-1.5 shrink-0">
        <button
          type="button"
          disabled={!armed()}
          onClick={() => props.onReply(props.prompt.confirmId, false)}
          class="rounded-full border border-[var(--hd-border-strong)] bg-hd-surface px-3.5 py-1.5 text-xs font-medium text-hd-green-100 hover:bg-hd-hover disabled:opacity-50 cursor-pointer disabled:cursor-not-allowed"
        >
          Cancel
        </button>
        <button
          type="button"
          disabled={!armed()}
          onClick={() => props.onReply(props.prompt.confirmId, true)}
          class="rounded-full bg-hd-green-500 px-3.5 py-1.5 text-xs font-semibold text-hd-void hover:bg-hd-green-400 shadow-[0_0_16px_rgba(16,185,129,0.35)] disabled:opacity-50 cursor-pointer disabled:cursor-not-allowed"
        >
          Now
        </button>
      </div>
    </div>
  );
}
