import { Show } from "solid-js";
import type { CompanionState } from "../types";

interface HellDiveMarkProps {
  size?: number;
  state?: CompanionState;
  micLevel?: number;
  class?: string;
}

/**
 * Original HellDive geometric dive-chevron emblem rendered in shades of emerald/mint/jade.
 * Scales crisply at any DPI with zero raster bloat and reacts live to all 7 companion states.
 */
export function HellDiveMark(props: HellDiveMarkProps) {
  const sz = () => props.size ?? 24;
  const st = () => props.state ?? "idle";
  const ringScale = () => 1 + Math.min(1, Math.max(0, props.micLevel ?? 0.5)) * 0.45;

  const leftFill = () => {
    switch (st()) {
      case "paused":
        return "#d9f99d";
      case "error":
        return "#fb7185";
      default:
        return "#4ade80";
    }
  };

  const rightFill = () => {
    switch (st()) {
      case "paused":
        return "#a16207";
      case "error":
        return "#be123c";
      default:
        return "#059669";
    }
  };

  const rimColor = () => {
    switch (st()) {
      case "paused":
        return "#fef08a";
      case "error":
        return "#fecdd3";
      default:
        return "#a7f3d0";
    }
  };

  return (
    <div
      class={`relative inline-flex items-center justify-center shrink-0 ${st() === "error" ? "animate-hd-shake" : ""} ${props.class ?? ""}`}
      style={{ width: `${sz()}px`, height: `${sz()}px` }}
      aria-hidden="true"
    >
      {/* Voice-reactive concentric emerald rings while Listening */}
      <Show when={st() === "listening"}>
        <span
          class="absolute inset-0 rounded-full border border-hd-green-400/60 animate-hd-ring"
          style={{ transform: `scale(${ringScale()})` }}
        />
        <span
          class="absolute inset-0 rounded-full border border-hd-lime/45 animate-hd-ring"
          style={{ "animation-delay": "0.55s" }}
        />
      </Show>

      {/* Soft ambient emerald glow for Working / Done */}
      <Show when={st() === "working" || st() === "done" || st() === "thinking"}>
        <span
          class="absolute inset-[-4px] rounded-full blur-md opacity-45"
          style={{ background: st() === "done" ? "#22c55e" : "#10b981" }}
        />
      </Show>

      {/* Chevron blade mark */}
      <div class="relative overflow-hidden rounded-[22%]" style={{ width: `${sz()}px`, height: `${sz()}px` }}>
        <svg viewBox="0 0 64 64" width={sz()} height={sz()} fill="none">
          <rect
            x="2"
            y="2"
            width="60"
            height="60"
            rx="15"
            fill="#030805"
            stroke={rimColor()}
            stroke-opacity="0.32"
            stroke-width="2"
          />
          <path d="M32 51L14 17L32 27.5Z" fill={leftFill()} />
          <path d="M32 51L32 27.5L50 17Z" fill={rightFill()} />
          <path
            d="M32 51L14 17L32 27.5L50 17Z"
            stroke={rimColor()}
            stroke-opacity="0.58"
            stroke-width="1.25"
            stroke-linejoin="round"
          />
          {/* Small inner glyph for Paused / Error / Done */}
          <Show when={st() === "paused"}>
            <rect x="27" y="29" width="3.5" height="10" rx="1" fill="#040806" />
            <rect x="33.5" y="29" width="3.5" height="10" rx="1" fill="#040806" />
          </Show>
          <Show when={st() === "error"}>
            <rect x="30.2" y="27" width="3.6" height="9" rx="1.5" fill="#040806" />
            <circle cx="32" cy="40.5" r="2.1" fill="#040806" />
          </Show>
          <Show when={st() === "done"}>
            <path
              d="M25.5 34.5L30 39L39 29.5"
              stroke="#040806"
              stroke-width="3.2"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          </Show>
        </svg>

        {/* Sweeping mint shimmer while Thinking */}
        <Show when={st() === "thinking"}>
          <div
            class="pointer-events-none absolute inset-y-0 w-1/2 bg-gradient-to-r from-transparent via-hd-bright/45 to-transparent animate-hd-shimmer"
          />
        </Show>
      </div>
    </div>
  );
}
