import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import { Copy, CornerDownLeft, Lock, Pause, Square, X } from "lucide-solid";
import type { CompanionSnapshot, CompanionState, DrawItem } from "../shared/types";
import { HellDiveMark } from "../shared/components/HellDiveMark";
import {
  DRAW_LIMITS,
  arrowMarkerId,
  clampDrawPoints,
  clampDrawText,
  clampDrawWidth,
  clampStepNumber,
  drawFillRgba,
  enforceDrawLimits,
  resolveDrawColor,
} from "./drawLimits";

function pointsToPath(points: Array<[number, number]>): string {
  if (points.length === 0) return "";
  return points.map(([x, y], i) => `${i === 0 ? "M" : "L"}${x} ${y}`).join(" ");
}

function curvedArrowPath(x1: number, y1: number, x2: number, y2: number): string {
  const mx = (x1 + x2) / 2;
  const my = (y1 + y2) / 2 - Math.min(48, Math.hypot(x2 - x1, y2 - y1) * 0.18);
  return `M ${x1} ${y1} Q ${mx} ${my} ${x2} ${y2}`;
}

export function stateDotColor(state: CompanionState): string {
  switch (state) {
    case "paused":
      return "#b5d645";
    case "error":
      return "#e5484d";
    case "done":
      return "#22c55e";
    default:
      return "#22c55e";
  }
}

export function LabelPill(props: {
  state: CompanionState;
  label: string;
  onStop?: () => void;
  onMouseEnter?: () => void;
  onMouseLeave?: () => void;
}) {
  return (
    <div
      class="hd-floating-surface pointer-events-auto inline-flex h-[26px] items-center gap-[7px] rounded-full pl-[10px] pr-[4px] text-[11px] font-medium text-hd-ink select-none"
      onMouseEnter={props.onMouseEnter}
      onMouseLeave={props.onMouseLeave}
    >
      <span
        class="h-[6px] w-[6px] shrink-0 rounded-full"
        style={{ background: stateDotColor(props.state) }}
      />
      <span
        class={`max-w-[180px] truncate whitespace-nowrap ${
          props.state === "thinking" ? "animate-hd-text-shimmer" : "text-hd-ink"
        }`}
      >
        {props.label}
      </span>
      <Show when={props.onStop}>
        <button
          type="button"
          aria-label="Stop"
          onClick={props.onStop}
          class="flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-full bg-hd-elevated text-hd-ink2 hover:bg-hd-hover hover:text-hd-ink cursor-pointer transition-colors"
        >
          <Square class="h-[6px] w-[6px] fill-current" />
        </button>
      </Show>
    </div>
  );
}

/**
 * Full-screen transparent click-through overlay (WDA_EXCLUDEFROMCAPTURE).
 * Crisp matte vector annotations — zero blurry neon glow filters.
 */
export function OverlayView(props: {
  companion: CompanionSnapshot;
  drawings: DrawItem[];
  drawPaused?: boolean;
  secureFieldBlocked?: boolean;
  onClearDrawings?: () => void;
  onStop?: () => void;
  onInsertAnswer?: (text: string) => void;
  onInteractiveChange?: (interactive: boolean) => void;
  contained?: boolean;
}) {
  const hoveredIds = new Set<string>();
  const [copiedId, setCopiedId] = createSignal<string | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;

  const interactiveEnter = (id: string) => {
    const wasEmpty = hoveredIds.size === 0;
    hoveredIds.add(id);
    if (wasEmpty) props.onInteractiveChange?.(true);
  };
  const interactiveLeave = (id: string) => {
    if (!hoveredIds.delete(id)) return;
    if (hoveredIds.size === 0) props.onInteractiveChange?.(false);
  };
  const clearAllInteractive = () => {
    if (hoveredIds.size === 0) return;
    hoveredIds.clear();
    props.onInteractiveChange?.(false);
  };
  const handleCopyAnswer = (id: string, value: string) => {
    navigator.clipboard?.writeText(value).catch(() => {});
    setCopiedId(id);
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => {
      copyTimer = undefined;
      setCopiedId(null);
    }, 1500);
  };

  const limited = createMemo(() => enforceDrawLimits(props.drawings));
  const visibleDrawings = createMemo(() =>
    props.secureFieldBlocked ? [] : limited().visible,
  );
  const arrowColors = createMemo(() => {
    const seen = new Set<string>();
    for (const d of visibleDrawings()) {
      if (d.kind === "arrow") seen.add(resolveDrawColor(d.color));
    }
    return [...seen];
  });
  const showTrail = createMemo(
    () => props.companion.trail.length > 1 && props.companion.state === "working",
  );

  // Prevent full-screen overlay from staying click-blocking if a hovered card
  // or LabelPill disappears on Esc/clear, idle transition, or secure-field masking.
  createEffect(() => {
    const activeIds = new Set<string>();
    for (const d of visibleDrawings()) {
      if (d.kind === "card" || d.kind === "answer") activeIds.add(d.id);
    }
    if (props.companion.state !== "idle") activeIds.add("__label_pill__");
    if (props.secureFieldBlocked) {
      clearAllInteractive();
      return;
    }
    for (const id of [...hoveredIds]) {
      if (!activeIds.has(id)) hoveredIds.delete(id);
    }
    if (hoveredIds.size === 0) props.onInteractiveChange?.(false);
  });

  onMount(() => {
    if (props.contained) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && visibleDrawings().length > 0 && props.onClearDrawings) {
        clearAllInteractive();
        props.onClearDrawings();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    onCleanup(() => {
      window.removeEventListener("keydown", onKeyDown);
      clearAllInteractive();
    });
  });

  onCleanup(() => {
    if (copyTimer) clearTimeout(copyTimer);
    clearAllInteractive();
  });

  const handleClear = () => {
    clearAllInteractive();
    props.onClearDrawings?.();
  };

  return (
    <div
      class={`${
        props.contained
          ? "relative h-[460px] w-full rounded-[10px] border border-[var(--hd-hairline-strong)] bg-hd-sunken"
          : "fixed inset-0"
      } overflow-hidden select-none pointer-events-none`}
    >
      <Show when={props.contained}>
        <div
          class="pointer-events-none absolute inset-0"
          style={{
            "background-image": "radial-gradient(rgba(255, 255, 255, 0.055) 1px, transparent 1px)",
            "background-size": "20px 20px",
          }}
        />
      </Show>

      <Show when={props.secureFieldBlocked || props.drawPaused}>
        <div class="hd-floating-surface pointer-events-none absolute left-4 top-4 z-40 inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[10.5px] font-medium text-hd-ink2">
          <Show
            when={props.secureFieldBlocked}
            fallback={<Pause class="h-3 w-3 text-[#b5d645]" />}
          >
            <Lock class="h-3 w-3 text-[#b5d645]" />
          </Show>
          <span>
            {props.secureFieldBlocked
              ? "Drawing hidden over secure field"
              : "Drawing paused"}
          </span>
        </div>
      </Show>

      <Show when={limited().evictedCount > 0 && props.contained}>
        <div class="pointer-events-none absolute right-4 top-4 z-40 rounded-[5px] border border-[var(--hd-hairline)] bg-hd-void/85 px-2 py-0.5 text-[10px] tabular-nums text-hd-ink3">
          {visibleDrawings().length}/{DRAW_LIMITS.maxOverlayDraws} visible ·{" "}
          {limited().keptCount}/{DRAW_LIMITS.maxOverlayKept} kept ·{" "}
          {limited().evictedCount} evicted
        </div>
      </Show>

      <svg class="pointer-events-none absolute inset-0 h-full w-full" aria-hidden="true">
        <defs>
          <For each={arrowColors()}>
            {(hex) => (
              <marker
                id={`hd-arrow-${hex.slice(1)}`}
                markerWidth="8"
                markerHeight="8"
                refX="7"
                refY="4"
                orient="auto"
              >
                <path d="M0,1 L7,4 L0,7 Z" fill={hex} />
              </marker>
            )}
          </For>
        </defs>

        <Show when={showTrail()}>
          <path
            d={pointsToPath(props.companion.trail)}
            fill="none"
            stroke="#22c55e"
            stroke-opacity="0.35"
            stroke-width="2"
            stroke-linecap="round"
            stroke-dasharray="4 5"
          />
        </Show>

        <Show when={props.companion.speculativeTarget}>
          {(tgt) => (
            <g>
              <circle
                cx={tgt().x}
                cy={tgt().y}
                r="20"
                fill="rgba(34, 197, 94, 0.06)"
                stroke="#22c55e"
                stroke-width="1.25"
                stroke-dasharray="4 4"
              />
              <circle cx={tgt().x} cy={tgt().y} r="3" fill="#22c55e" />
            </g>
          )}
        </Show>

        <For each={visibleDrawings()}>
          {(d) => {
            const color = () => resolveDrawColor(d.color);
            return (
              <>
                <Show when={d.kind === "box"}>
                  <rect
                    x={d.x ?? 0}
                    y={d.y ?? 0}
                    width={Math.max(0, d.w ?? 0)}
                    height={Math.max(0, d.h ?? 0)}
                    rx="8"
                    fill={drawFillRgba(d.color, 0.07)}
                    stroke={color()}
                    stroke-width={clampDrawWidth(d.width, 1.75)}
                  />
                </Show>
                <Show when={d.kind === "circle"}>
                  <circle
                    cx={d.x ?? 0}
                    cy={d.y ?? 0}
                    r={Math.max(0, d.r ?? 24)}
                    fill={drawFillRgba(d.color, 0.07)}
                    stroke={color()}
                    stroke-width={clampDrawWidth(d.width, 2)}
                  />
                </Show>
                <Show when={d.kind === "ellipse"}>
                  <ellipse
                    cx={(d.x ?? 0) + Math.max(0, d.w ?? 0) / 2}
                    cy={(d.y ?? 0) + Math.max(0, d.h ?? 0) / 2}
                    rx={Math.max(0, d.w ?? 40) / 2}
                    ry={Math.max(0, d.h ?? 24) / 2}
                    fill={drawFillRgba(d.color, 0.07)}
                    stroke={color()}
                    stroke-width={clampDrawWidth(d.width, 1.75)}
                  />
                </Show>
                <Show when={d.kind === "line"}>
                  <line
                    x1={d.x1 ?? 0}
                    y1={d.y1 ?? 0}
                    x2={d.x2 ?? 0}
                    y2={d.y2 ?? 0}
                    stroke={color()}
                    stroke-width={clampDrawWidth(d.width, 2)}
                    stroke-linecap="round"
                  />
                </Show>
                <Show when={d.kind === "arrow"}>
                  <path
                    d={curvedArrowPath(d.x1 ?? 0, d.y1 ?? 0, d.x2 ?? 0, d.y2 ?? 0)}
                    fill="none"
                    stroke={color()}
                    stroke-width={clampDrawWidth(d.width, 2)}
                    stroke-linecap="round"
                    marker-end={`url(#${arrowMarkerId(d.color)})`}
                  />
                </Show>
                <Show when={d.kind === "stroke" || d.kind === "pen"}>
                  <path
                    d={pointsToPath(clampDrawPoints(d.points, d.kind))}
                    fill="none"
                    stroke={color()}
                    stroke-width={clampDrawWidth(d.width, 2.5)}
                    stroke-linecap="round"
                    stroke-linejoin="round"
                  />
                </Show>
                <Show when={d.kind === "marker"}>
                  <path
                    d={pointsToPath(clampDrawPoints(d.points, d.kind))}
                    fill="none"
                    stroke={color()}
                    stroke-opacity="0.25"
                    stroke-width={clampDrawWidth(d.width, 12)}
                    stroke-linecap="round"
                    stroke-linejoin="round"
                  />
                </Show>
              </>
            );
          }}
        </For>
      </svg>

      <For each={visibleDrawings()}>
        {(d) => {
          const text = () => clampDrawText(d.text, d.kind);
          return (
            <>
              <Show when={d.kind === "box" && text()}>
                <div
                  class="absolute rounded-[5px] border border-[var(--hd-hairline-strong)] bg-hd-void/95 px-2 py-0.5 text-[10px] font-medium text-hd-ink"
                  style={{ left: `${Math.max(4, d.x ?? 0)}px`, top: `${Math.max(4, (d.y ?? 0) - 22)}px` }}
                >
                  {text()}
                </div>
              </Show>

              <Show when={d.kind === "step"}>
                <div
                  class="absolute flex h-[20px] w-[20px] -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full border border-white/80 text-[10px] font-bold text-[#04140a]"
                  style={{
                    left: `${d.x ?? 0}px`,
                    top: `${d.y ?? 0}px`,
                    background: resolveDrawColor(d.color),
                  }}
                >
                  {clampStepNumber(d.step)}
                </div>
              </Show>

              <Show when={(d.kind === "label" || d.kind === "text") && text()}>
                <div
                  class="hd-floating-surface absolute rounded-full px-2.5 py-1 text-[10.5px] font-medium text-hd-ink"
                  style={{ left: `${Math.max(4, d.x ?? 0)}px`, top: `${Math.max(4, d.y ?? 0)}px` }}
                >
                  {text()}
                </div>
              </Show>

              <Show when={d.kind === "arrow" && text()}>
                <div
                  class="absolute rounded-[5px] border border-[var(--hd-hairline-strong)] bg-hd-void/95 px-2 py-0.5 text-[10px] font-medium text-hd-ink2"
                  style={{
                    left: `${Math.max(4, ((d.x1 ?? 0) + (d.x2 ?? 0)) / 2 - 28)}px`,
                    top: `${Math.max(4, ((d.y1 ?? 0) + (d.y2 ?? 0)) / 2 - 34)}px`,
                  }}
                >
                  {text()}
                </div>
              </Show>

              <Show when={d.kind === "card"}>
                <div
                  class="hd-floating-surface pointer-events-auto absolute max-w-[calc(100%-8px)] rounded-[8px] p-3 text-[11px] text-hd-ink2"
                  style={{
                    left: `${Math.max(4, d.x ?? 0)}px`,
                    top: `${Math.max(4, d.y ?? 0)}px`,
                    width: `${d.w ?? 240}px`,
                  }}
                  onMouseEnter={() => interactiveEnter(d.id)}
                  onMouseLeave={() => interactiveLeave(d.id)}
                >
                  <div class="whitespace-pre-line leading-relaxed">{text()}</div>
                  <Show when={props.onClearDrawings}>
                    <button
                      type="button"
                      aria-label="Clear ink"
                      onClick={handleClear}
                      class="mt-2 inline-flex items-center gap-1 rounded-[4px] border border-[var(--hd-hairline)] bg-hd-void px-2 py-0.5 text-[9.5px] text-hd-ink3 hover:text-hd-ink cursor-pointer"
                    >
                      <X class="h-2.5 w-2.5" /> Clear (Esc)
                    </button>
                  </Show>
                </div>
              </Show>

              <Show when={d.kind === "answer"}>
                <div
                  class="hd-popover-shell pointer-events-auto absolute max-w-[calc(100%-8px)] rounded-[8px] p-3 text-[11px] text-hd-ink"
                  style={{
                    left: `${Math.max(4, d.x ?? 0)}px`,
                    top: `${Math.max(4, d.y ?? 0)}px`,
                    width: `${d.w ?? 290}px`,
                  }}
                  onMouseEnter={() => interactiveEnter(d.id)}
                  onMouseLeave={() => interactiveLeave(d.id)}
                >
                  <div class="mb-1.5 flex items-center justify-between text-[10px] font-medium uppercase tracking-[0.04em] text-hd-ink3">
                    <span>Answer</span>
                    <div class="flex items-center gap-1 normal-case tracking-normal">
                      <button
                        type="button"
                        onClick={() => handleCopyAnswer(d.id, text())}
                        class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] text-hd-ink3 hover:bg-hd-hover hover:text-hd-ink cursor-pointer"
                      >
                        <Copy class="h-2.5 w-2.5" /> {copiedId() === d.id ? "Copied" : "Copy"}
                      </button>
                      <Show when={props.onInsertAnswer}>
                        <button
                          type="button"
                          onClick={() => props.onInsertAnswer?.(text())}
                          class="inline-flex items-center gap-1 rounded bg-hd-canopy/15 px-1.5 py-0.5 text-[10px] text-hd-canopy-hi hover:bg-hd-canopy/25 cursor-pointer"
                        >
                          <CornerDownLeft class="h-2.5 w-2.5" /> Insert
                        </button>
                      </Show>
                      <Show when={props.onClearDrawings}>
                        <button
                          type="button"
                          aria-label="Dismiss answer"
                          onClick={handleClear}
                          class="inline-flex items-center justify-center rounded p-0.5 text-hd-ink3 hover:bg-hd-hover hover:text-hd-ink cursor-pointer"
                        >
                          <X class="h-2.5 w-2.5" />
                        </button>
                      </Show>
                    </div>
                  </div>
                  <div class="whitespace-pre-line leading-relaxed text-hd-ink2">{text()}</div>
                </div>
              </Show>
            </>
          );
        }}
      </For>

      <div
        class="pointer-events-none absolute flex flex-col items-center gap-[8px] transition-transform duration-300 ease-out"
        style={{
          left: `${props.companion.x}px`,
          top: `${props.companion.y}px`,
          transform: "translate(-50%, -50%)",
        }}
      >
        <HellDiveMark size={36} state={props.companion.state} micLevel={props.companion.micLevel} />
        <Show when={props.companion.state !== "idle"}>
          <LabelPill
            state={props.companion.state}
            label={props.companion.label}
            onStop={props.onStop}
            onMouseEnter={() => interactiveEnter("__label_pill__")}
            onMouseLeave={() => interactiveLeave("__label_pill__")}
          />
        </Show>
      </div>
    </div>
  );
}
