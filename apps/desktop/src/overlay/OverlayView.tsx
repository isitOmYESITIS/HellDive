import { For, Show, createMemo } from "solid-js";
import { Copy, CornerDownLeft, Square, X } from "lucide-solid";
import type { CompanionSnapshot, DrawItem } from "../shared/types";
import { HellDiveMark } from "../shared/components/HellDiveMark";

function pointsToPath(points: Array<[number, number]>): string {
  if (points.length === 0) return "";
  return points.map(([x, y], i) => `${i === 0 ? "M" : "L"}${x} ${y}`).join(" ");
}

function curvedArrowPath(x1: number, y1: number, x2: number, y2: number): string {
  const mx = (x1 + x2) / 2;
  const my = (y1 + y2) / 2 - Math.min(48, Math.hypot(x2 - x1, y2 - y1) * 0.18);
  return `M ${x1} ${y1} Q ${mx} ${my} ${x2} ${y2}`;
}

/**
 * Full-screen transparent overlay rendering:
 * 1. All 14 annotation/ink primitives (box, circle, ellipse, line, arrow, stroke, step, label, card, text, pen, marker, answer)
 * 2. Companion dive-chevron buddy with 7 live states + trail + speculative safety target ring
 */
export function OverlayView(props: {
  companion: CompanionSnapshot;
  drawings: DrawItem[];
  onClearDrawings?: () => void;
  onStop?: () => void;
  onInsertAnswer?: (text: string) => void;
  onInteractiveChange?: (interactive: boolean) => void;
  contained?: boolean; // true inside the preview showcase frame
}) {
  const dotColor = createMemo(() => {
    switch (props.companion.state) {
      case "paused":
        return "#eab308";
      case "error":
        return "#f43f5e";
      case "done":
      case "listening":
        return "#4ade80";
      default:
        return "#34d399";
    }
  });

  const interactiveEnter = () => props.onInteractiveChange?.(true);
  const interactiveLeave = () => props.onInteractiveChange?.(false);

  return (
    <div
      class={`${
        props.contained ? "relative h-[460px] w-full rounded-2xl border border-[var(--hd-border-strong)] bg-hd-void/90" : "fixed inset-0"
      } overflow-hidden select-none pointer-events-none`}
    >
      {/* Subtle tactical backdrop only in preview showcase mode */}
      <Show when={props.contained}>
        <div class="hd-grid-bg pointer-events-none absolute inset-0 opacity-75" />
      </Show>

      {/* SVG Draw Layer (boxes, circles, ellipses, lines, arrows, strokes, pen, marker, companion trail) */}
      <svg class="pointer-events-none absolute inset-0 h-full w-full" aria-hidden="true">
        <defs>
          <marker
            id="hd-arrow-head"
            markerWidth="9"
            markerHeight="9"
            refX="7"
            refY="4.5"
            orient="auto"
          >
            <path d="M0,1 L8,4.5 L0,8 Z" fill="#6ee7b7" />
          </marker>
          <filter id="hd-emerald-glow" x="-30%" y="-30%" width="160%" height="160%">
            <feGaussianBlur stdDeviation="3.5" result="blur" />
            <feMerge>
              <feMergeNode in="blur" />
              <feMergeNode in="SourceGraphic" />
            </feMerge>
          </filter>
        </defs>

        {/* Companion flying trail */}
        <Show when={props.companion.trail.length > 1 && props.companion.state === "working"}>
          <path
            d={pointsToPath(props.companion.trail)}
            fill="none"
            stroke="#34d399"
            stroke-opacity="0.38"
            stroke-width="2.5"
            stroke-linecap="round"
            stroke-dasharray="5 6"
          />
        </Show>

        {/* Speculative target ring while safety gate decides */}
        <Show when={props.companion.speculativeTarget}>
          {(tgt) => (
            <g>
              <circle
                cx={tgt().x}
                cy={tgt().y}
                r="22"
                fill="rgba(16,185,129,0.08)"
                stroke="#34d399"
                stroke-width="1.5"
                stroke-dasharray="4 4"
              />
              <circle cx={tgt().x} cy={tgt().y} r="3.5" fill="#4ade80" />
            </g>
          )}
        </Show>

        {/* Vector Draw Primitives */}
        <For each={props.drawings}>
          {(d) => (
            <>
              <Show when={d.kind === "box"}>
                <rect
                  x={d.x ?? 0}
                  y={d.y ?? 0}
                  width={d.w ?? 0}
                  height={d.h ?? 0}
                  rx="10"
                  fill={`${d.color}14`}
                  stroke={d.color}
                  stroke-width={d.width ?? 2}
                  filter="url(#hd-emerald-glow)"
                />
              </Show>
              <Show when={d.kind === "circle"}>
                <circle
                  cx={d.x ?? 0}
                  cy={d.y ?? 0}
                  r={d.r ?? 24}
                  fill={`${d.color}14`}
                  stroke={d.color}
                  stroke-width={d.width ?? 2.5}
                  filter="url(#hd-emerald-glow)"
                />
              </Show>
              <Show when={d.kind === "ellipse"}>
                <ellipse
                  cx={(d.x ?? 0) + (d.w ?? 0) / 2}
                  cy={(d.y ?? 0) + (d.h ?? 0) / 2}
                  rx={(d.w ?? 40) / 2}
                  ry={(d.h ?? 24) / 2}
                  fill={`${d.color}14`}
                  stroke={d.color}
                  stroke-width={d.width ?? 2}
                />
              </Show>
              <Show when={d.kind === "line"}>
                <line
                  x1={d.x1 ?? 0}
                  y1={d.y1 ?? 0}
                  x2={d.x2 ?? 0}
                  y2={d.y2 ?? 0}
                  stroke={d.color}
                  stroke-width={d.width ?? 2.5}
                  stroke-linecap="round"
                />
              </Show>
              <Show when={d.kind === "arrow"}>
                <path
                  d={curvedArrowPath(d.x1 ?? 0, d.y1 ?? 0, d.x2 ?? 0, d.y2 ?? 0)}
                  fill="none"
                  stroke={d.color}
                  stroke-width={d.width ?? 2.5}
                  stroke-linecap="round"
                  marker-end="url(#hd-arrow-head)"
                />
              </Show>
              <Show when={d.kind === "stroke" || d.kind === "pen"}>
                <path
                  d={pointsToPath(d.points ?? [])}
                  fill="none"
                  stroke={d.color}
                  stroke-width={d.width ?? 3}
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </Show>
              <Show when={d.kind === "marker"}>
                <path
                  d={pointsToPath(d.points ?? [])}
                  fill="none"
                  stroke={d.color}
                  stroke-opacity="0.32"
                  stroke-width={d.width ?? 14}
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </Show>
            </>
          )}
        </For>
      </svg>

      {/* HTML/Glass Overlay Primitives (labels, step badges, glass cards, markdown answer cards) */}
      <For each={props.drawings}>
        {(d) => (
          <>
            <Show when={d.kind === "box" && d.text}>
              <div
                class="absolute rounded-md border border-hd-green-400/40 bg-hd-black/90 px-2 py-0.5 font-mono text-[10.5px] font-medium text-hd-green-200 shadow-lg"
                style={{ left: `${d.x ?? 0}px`, top: `${(d.y ?? 0) - 22}px` }}
              >
                {d.text}
              </div>
            </Show>

            <Show when={d.kind === "step"}>
              <div
                class="absolute flex h-6 w-6 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full border border-hd-bright/60 bg-hd-green-500 font-mono text-xs font-bold text-hd-void shadow-[0_0_16px_rgba(74,222,128,0.55)]"
                style={{ left: `${d.x ?? 0}px`, top: `${d.y ?? 0}px` }}
              >
                {d.step ?? 1}
              </div>
            </Show>

            <Show when={(d.kind === "label" || d.kind === "text") && d.text}>
              <div
                class="absolute rounded-full border border-hd-green-400/40 bg-hd-black/90 px-2.5 py-1 text-[11px] font-medium text-hd-green-100 shadow-lg"
                style={{ left: `${d.x ?? 0}px`, top: `${d.y ?? 0}px` }}
              >
                {d.text}
              </div>
            </Show>

            <Show when={d.kind === "arrow" && d.text}>
              <div
                class="absolute rounded-md border border-hd-green-400/35 bg-hd-black/92 px-2 py-0.5 text-[10.5px] font-medium text-hd-green-200"
                style={{
                  left: `${((d.x1 ?? 0) + (d.x2 ?? 0)) / 2 - 28}px`,
                  top: `${((d.y1 ?? 0) + (d.y2 ?? 0)) / 2 - 36}px`,
                }}
              >
                {d.text}
              </div>
            </Show>

            <Show when={d.kind === "card"}>
              <div
                class="hd-glass pointer-events-auto absolute rounded-xl p-3 text-xs text-hd-green-100 shadow-2xl"
                style={{ left: `${d.x ?? 0}px`, top: `${d.y ?? 0}px`, width: `${d.w ?? 240}px` }}
                onMouseEnter={interactiveEnter}
                onMouseLeave={interactiveLeave}
              >
                <div class="whitespace-pre-line leading-relaxed">{d.text}</div>
                <Show when={props.onClearDrawings}>
                  <button
                    type="button"
                    aria-label="Clear ink"
                    onClick={props.onClearDrawings}
                    class="mt-2 inline-flex items-center gap-1 rounded-md border border-[var(--hd-border)] bg-hd-black/80 px-2 py-0.5 text-[10px] text-hd-sage hover:text-hd-green-200 cursor-pointer"
                  >
                    <X class="h-2.5 w-2.5" /> Clear (Esc)
                  </button>
                </Show>
              </div>
            </Show>

            <Show when={d.kind === "answer"}>
              <div
                class="hd-panel pointer-events-auto absolute rounded-xl p-3.5 text-xs text-hd-green-50"
                style={{ left: `${d.x ?? 0}px`, top: `${d.y ?? 0}px`, width: `${d.w ?? 300}px` }}
                onMouseEnter={interactiveEnter}
                onMouseLeave={interactiveLeave}
              >
                <div class="mb-1.5 flex items-center justify-between text-[10.5px] font-mono uppercase tracking-wider text-hd-green-400">
                  <span>Answer</span>
                  <div class="flex items-center gap-1">
                    <button
                      type="button"
                      onClick={() => navigator.clipboard?.writeText(d.text ?? "").catch(() => {})}
                      class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] text-hd-sage hover:bg-hd-green-500/15 hover:text-hd-green-200 cursor-pointer"
                    >
                      <Copy class="h-2.5 w-2.5" /> Copy
                    </button>
                    <Show when={props.onInsertAnswer}>
                      <button
                        type="button"
                        onClick={() => props.onInsertAnswer?.(d.text ?? "")}
                        class="inline-flex items-center gap-1 rounded bg-hd-green-500/20 px-1.5 py-0.5 text-[10px] text-hd-green-200 hover:bg-hd-green-500/30 cursor-pointer"
                      >
                        <CornerDownLeft class="h-2.5 w-2.5" /> Insert
                      </button>
                    </Show>
                  </div>
                </div>
                <div class="whitespace-pre-line leading-relaxed text-hd-green-100">{d.text}</div>
              </div>
            </Show>
          </>
        )}
      </For>

      {/* Companion Buddy + Status Pill */}
      <div
        class="pointer-events-none absolute flex flex-col items-center gap-2 transition-transform duration-300 ease-out"
        style={{
          left: `${props.companion.x}px`,
          top: `${props.companion.y}px`,
          transform: "translate(-50%, -50%)",
        }}
      >
        <HellDiveMark size={38} state={props.companion.state} micLevel={props.companion.micLevel} />
        <Show when={props.companion.state !== "idle"}>
          <div
            class="hd-glass pointer-events-auto flex items-center gap-2 rounded-full px-3 py-1 text-[11.5px] font-medium text-hd-green-50 shadow-xl"
            onMouseEnter={interactiveEnter}
            onMouseLeave={interactiveLeave}
          >
            <span class="h-2 w-2 rounded-full" style={{ background: dotColor() }} />
            <span class="max-w-[180px] truncate">{props.companion.label}</span>
            <Show when={props.onStop}>
              <button
                type="button"
                aria-label="Stop"
                onClick={props.onStop}
                class="flex h-4 w-4 items-center justify-center rounded-full bg-hd-elevated text-hd-green-200 hover:bg-hd-danger/30 hover:text-[#fecdd3] cursor-pointer"
              >
                <Square class="h-2 w-2 fill-current" />
              </button>
            </Show>
          </div>
        </Show>
      </div>
    </div>
  );
}
