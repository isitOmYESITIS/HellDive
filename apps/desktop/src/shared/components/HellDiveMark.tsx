import { Show } from "solid-js";
import type { CompanionState } from "../types";

interface HellDiveMarkProps {
  size?: number;
  state?: CompanionState;
  micLevel?: number;
  burst?: boolean;
  /** Shows a richer multi-layered floating glow when used as the bare desktop logo. */
  floating?: boolean;
  class?: string;
}

/**
 * HellDive clean-room geometric logo mark (Apache-2.0, original SVG).
 * Renders purely as a transparent circular emblem — zero backing box or square frame.
 */
export function HellDiveMark(props: HellDiveMarkProps) {
  const sz = () => props.size ?? 28;
  const st = () => props.state ?? "idle";
  const ringScale = () => 1 + Math.min(1, Math.max(0, props.micLevel ?? 0.55)) * 0.72;
  const gradId = () => `hd-dot-grad-${st()}-${sz()}-${props.floating ? "f" : "i"}`;
  const rimGradId = () => `hd-rim-grad-${st()}-${sz()}-${props.floating ? "f" : "i"}`;

  const stops = (): [string, string] => {
    switch (st()) {
      case "paused":
        return ["#d4f066", "#8ea92c"];
      case "error":
        return ["#fb7185", "#e11d48"];
      default:
        return ["#4ade80", "#16a34a"];
    }
  };

  const glowColor = (): string => {
    switch (st()) {
      case "paused":
        return "rgba(181, 214, 69, 0.34)";
      case "error":
        return "rgba(229, 72, 77, 0.42)";
      case "listening":
      case "working":
      case "thinking":
        return "rgba(34, 197, 94, 0.44)";
      default:
        return "rgba(34, 197, 94, 0.24)";
    }
  };

  const isFilled = () => st() === "error" || st() === "done";
  const isInverted = () => st() === "working";

  return (
    <div
      class={`relative inline-flex shrink-0 items-center justify-center bg-transparent ${
        st() === "error" ? "animate-hd-shake" : st() === "idle" ? "animate-hd-breath" : ""
      } ${props.class ?? ""}`}
      style={{
        width: `${sz()}px`,
        height: `${sz()}px`,
      }}
      aria-hidden="true"
    >
      {/* Concentric voice-reactive pulse rings when Listening */}
      <Show when={st() === "listening"}>
        <span
          class="pointer-events-none absolute inset-[6%] rounded-full border border-hd-canopy/65 animate-hd-ring"
          style={{ transform: `scale(${ringScale()})` }}
        />
        <span
          class="pointer-events-none absolute inset-[6%] rounded-full border border-hd-canopy/35 animate-hd-ring"
          style={{ "animation-delay": "0.6s" }}
        />
      </Show>

      {/* Expanding confirmation ring on Done */}
      <Show when={props.burst || st() === "done"}>
        <span class="pointer-events-none absolute inset-[8%] rounded-full border border-hd-landed/50 animate-hd-ring" />
      </Show>

      <svg
        viewBox="0 0 32 32"
        width={sz()}
        height={sz()}
        fill="none"
        class="block overflow-visible"
        style={{
          filter: props.floating
            ? `drop-shadow(0 8px 18px rgba(0, 0, 0, 0.58)) drop-shadow(0 0 12px ${glowColor()})`
            : "drop-shadow(0 2px 5px rgba(0, 0, 0, 0.42))",
        }}
      >
        <defs>
          <linearGradient id={gradId()} x1="5" y1="5" x2="27" y2="27" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stop-color={stops()[0]} />
            <stop offset="100%" stop-color={stops()[1]} />
          </linearGradient>
          <linearGradient id={rimGradId()} x1="4" y1="3" x2="28" y2="29" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stop-color="rgba(255, 255, 255, 0.98)" />
            <stop offset="100%" stop-color="rgba(220, 226, 223, 0.92)" />
          </linearGradient>
        </defs>

        {/* Crisp outer contrast rim (perfect circle, no bounding box) */}
        <circle cx="16" cy="16" r="13" fill={`url(#${rimGradId()})`} />

        {/* Working: dark obsidian ring + luminous emerald core */}
        <Show when={isInverted()}>
          <circle cx="16" cy="16" r="11" fill="#0d0e11" />
          <circle cx="16" cy="16" r="7.4" fill={`url(#${gradId()})`} />
          <circle cx="13.6" cy="13.6" r="2.2" fill="rgba(255, 255, 255, 0.28)" />
        </Show>

        {/* Error / Done: solid colored emblem */}
        <Show when={isFilled()}>
          <circle cx="16" cy="16" r="10.8" fill={`url(#${gradId()})`} />
        </Show>

        {/* Idle / Listening / Thinking / Paused: vibrant ring + deep obsidian core */}
        <Show when={!isInverted() && !isFilled()}>
          <circle cx="16" cy="16" r="10.8" fill={`url(#${gradId()})`} />
          <circle cx="16" cy="16" r="5.9" fill="#0c0d10" />
          <circle cx="14.1" cy="14.1" r="1.4" fill="rgba(255, 255, 255, 0.14)" />
        </Show>

        {/* Thinking: rotating mint arc */}
        <Show when={st() === "thinking"}>
          <g class="animate-hd-spin" style={{ "transform-origin": "16px 16px" }}>
            <circle
              cx="16"
              cy="16"
              r="8.4"
              stroke="rgba(236, 253, 245, 0.94)"
              stroke-width="2.6"
              stroke-linecap="round"
              stroke-dasharray="17 38"
            />
          </g>
        </Show>

        {/* Paused: double vertical pause bars */}
        <Show when={st() === "paused"}>
          <rect x="13.4" y="12.6" width="2" height="6.8" rx="0.9" fill="#d4f066" />
          <rect x="16.6" y="12.6" width="2" height="6.8" rx="0.9" fill="#d4f066" />
        </Show>

        {/* Error: bold exclamation glyph */}
        <Show when={st() === "error"}>
          <rect x="14.8" y="10" width="2.4" height="7.4" rx="1.2" fill="#ffffff" />
          <circle cx="16" cy="20.4" r="1.4" fill="#ffffff" />
        </Show>

        {/* Done: clean dark checkmark */}
        <Show when={st() === "done"}>
          <path
            d="M11.6 16.3L14.7 19.4L20.6 13"
            stroke="#04150a"
            stroke-width="2.6"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </Show>
      </svg>
    </div>
  );
}
