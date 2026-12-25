import { For, Show, createMemo } from "solid-js";
import { Copy, CornerDownLeft, Square, X } from "lucide-solid";
import type { CompanionSnapshot, CompanionState, DrawItem } from "../shared/types";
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
  onClearDrawings?: () => void;
  onStop?: () => void;
  onInsertAnswer?: (text: string) => void;
  onInteractiveChange?: (interactive: boolean) => void;
  contained?: boolean;
}) {
  const interactiveEnter = () => props.onInteractiveChange?.(true);
  const interactiveLeave = () => props.onInteractiveChange?.(false);
  const showTrail = createMemo(() => props.companion.trail.length > 1 && props.companion.state === "working");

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

      <svg class="pointer-events-none absolute inset-0 h-full w-full" aria-hidden="true">
        <defs>
          <marker
            id="hd-arrow-head"
            markerWidth="8"
            markerHeight="8"
            refX="7"
            refY="4"
            orient="auto"
          >
            <path d="M0,1 L7,4 L0,7 Z" fill="#22c55e" />
          </marker>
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

        <For each={props.drawings}>
          {(d) => (
            <>
              <Show when={d.kind === "box"}>
                <rect
                  x={d.x ?? 0}
                  y={d.y ?? 0}
                  width={d.w ?? 0}
                  height={d.h ?? 0}
                  rx="8"
                  fill={`${d.color}12`}
                  stroke={d.color}
                  stroke-width={d.width ?? 1.75}
                />
              </Show>
              <Show when={d.kind === "circle"}>
                <circle
                  cx={d.x ?? 0}
                  cy={d.y ?? 0}
                  r={d.r ?? 24}
                  fill={`${d.color}12`}
                  stroke={d.color}
                  stroke-width={d.width ?? 2}
                />
              </Show>
              <Show when={d.kind === "ellipse"}>
                <ellipse
                  cx={(d.x ?? 0) + (d.w ?? 0) / 2}
                  cy={(d.y ?? 0) + (d.h ?? 0) / 2}
                  rx={(d.w ?? 40) / 2}
                  ry={(d.h ?? 24) / 2}
                  fill={`${d.color}12`}
                  stroke={d.color}
                  stroke-width={d.width ?? 1.75}
                />
              </Show>
              <Show when={d.kind === "line"}>
                <line
                  x1={d.x1 ?? 0}
                  y1={d.y1 ?? 0}
                  x2={d.x2 ?? 0}
                  y2={d.y2 ?? 0}
                  stroke={d.color}
                  stroke-width={d.width ?? 2}
                  stroke-linecap="round"
                />
              </Show>
              <Show when={d.kind === "arrow"}>
                <path
                  d={curvedArrowPath(d.x1 ?? 0, d.y1 ?? 0, d.x2 ?? 0, d.y2 ?? 0)}
                  fill="none"
                  stroke={d.color}
                  stroke-width={d.width ?? 2}
                  stroke-linecap="round"
                  marker-end="url(#hd-arrow-head)"
                />
              </Show>
              <Show when={d.kind === "stroke" || d.kind === "pen"}>
                <path
                  d={pointsToPath(d.points ?? [])}
                  fill="none"
                  stroke={d.color}
                  stroke-width={d.width ?? 2.5}
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </Show>
              <Show when={d.kind === "marker"}>
                <path
                  d={pointsToPath(d.points ?? [])}
                  fill="none"
                  stroke={d.color}
                  stroke-opacity="0.25"
                  stroke-width={d.width ?? 12}
                  stroke-linecap="round"
                  stroke-linejoin="round"
                />
              </Show>
            </>
          )}
        </For>
      </svg>

      <For each={props.drawings}>
        {(d) => (
          <>
            <Show when={d.kind === "box" && d.text}>
              <div
                class="absolute rounded-[5px] border border-[var(--hd-hairline-strong)] bg-hd-void/95 px-2 py-0.5 text-[10px] font-medium text-hd-ink"
                style={{ left: `${d.x ?? 0}px`, top: `${(d.y ?? 0) - 22}px` }}
              >
                {d.text}
              </div>
            </Show>

            <Show when={d.kind === "step"}>
              <div
                class="absolute flex h-[20px] w-[20px] -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full border border-white/80 bg-hd-canopy text-[10px] font-bold text-[#04140a]"
                style={{ left: `${d.x ?? 0}px`, top: `${d.y ?? 0}px` }}
              >
                {d.step ?? 1}
              </div>
            </Show>

            <Show when={(d.kind === "label" || d.kind === "text") && d.text}>
              <div
                class="hd-floating-surface absolute rounded-full px-2.5 py-1 text-[10.5px] font-medium text-hd-ink"
                style={{ left: `${d.x ?? 0}px`, top: `${d.y ?? 0}px` }}
              >
                {d.text}
              </div>
            </Show>

            <Show when={d.kind === "arrow" && d.text}>
              <div
                class="absolute rounded-[5px] border border-[var(--hd-hairline-strong)] bg-hd-void/95 px-2 py-0.5 text-[10px] font-medium text-hd-ink2"
                style={{
                  left: `${((d.x1 ?? 0) + (d.x2 ?? 0)) / 2 - 28}px`,
                  top: `${((d.y1 ?? 0) + (d.y2 ?? 0)) / 2 - 34}px`,
                }}
              >
                {d.text}
              </div>
            </Show>

            <Show when={d.kind === "card"}>
              <div
                class="hd-floating-surface pointer-events-auto absolute rounded-[8px] p-3 text-[11px] text-hd-ink2"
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
                    class="mt-2 inline-flex items-center gap-1 rounded-[4px] border border-[var(--hd-hairline)] bg-hd-void px-2 py-0.5 text-[9.5px] text-hd-ink3 hover:text-hd-ink cursor-pointer"
                  >
                    <X class="h-2.5 w-2.5" /> Clear (Esc)
                  </button>
                </Show>
              </div>
            </Show>

            <Show when={d.kind === "answer"}>
              <div
                class="hd-popover-shell pointer-events-auto absolute rounded-[8px] p-3 text-[11px] text-hd-ink"
                style={{ left: `${d.x ?? 0}px`, top: `${d.y ?? 0}px`, width: `${d.w ?? 290}px` }}
                onMouseEnter={interactiveEnter}
                onMouseLeave={interactiveLeave}
              >
                <div class="mb-1.5 flex items-center justify-between text-[10px] font-medium uppercase tracking-[0.04em] text-hd-ink3">
                  <span>Answer</span>
                  <div class="flex items-center gap-1 normal-case tracking-normal">
                    <button
                      type="button"
                      onClick={() => navigator.clipboard?.writeText(d.text ?? "").catch(() => {})}
                      class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] text-hd-ink3 hover:bg-hd-hover hover:text-hd-ink cursor-pointer"
                    >
                      <Copy class="h-2.5 w-2.5" /> Copy
                    </button>
                    <Show when={props.onInsertAnswer}>
                      <button
                        type="button"
                        onClick={() => props.onInsertAnswer?.(d.text ?? "")}
                        class="inline-flex items-center gap-1 rounded bg-hd-canopy/15 px-1.5 py-0.5 text-[10px] text-hd-canopy-hi hover:bg-hd-canopy/25 cursor-pointer"
                      >
                        <CornerDownLeft class="h-2.5 w-2.5" /> Insert
                      </button>
                    </Show>
                  </div>
                </div>
                <div class="whitespace-pre-line leading-relaxed text-hd-ink2">{d.text}</div>
              </div>
            </Show>
          </>
        )}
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
            onMouseEnter={interactiveEnter}
            onMouseLeave={interactiveLeave}
          />
        </Show>
      </div>
    </div>
  );
}
