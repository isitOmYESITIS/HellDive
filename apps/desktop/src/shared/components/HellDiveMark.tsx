import { Show } from "solid-js";
import type { CompanionState } from "../types";

interface HellDiveMarkProps {
  size?: number;
  state?: CompanionState;
  micLevel?: number;
  burst?: boolean;
  class?: string;
}

/**
 * HellDive clean-room dot/ring companion mark (Apache-2.0, original geometric SVG).
 * Each of the 7 states differs in both geometry and color so status reads at a glance.
 */
export function HellDiveMark(props: HellDiveMarkProps) {
  const sz = () => props.size ?? 28;
  const st = () => props.state ?? "idle";
  const ringScale = () => 1 + Math.min(1, Math.max(0, props.micLevel ?? 0.55)) * 0.78;
  const gradId = () => `hd-dot-grad-${st()}-${sz()}`;

  const stops = (): [string, string] => {
    switch (st()) {
      case "paused":
        return ["#cbe85c", "#8ea92c"];
      case "error":
        return ["#f26d72", "#d9363c"];
      default:
        return ["#4ade80", "#16a34a"];
    }
  };

  const isFilled = () => st() === "error" || st() === "done";
  const isInverted = () => st() === "working";

  return (
    <div
      class={`relative inline-flex items-center justify-center shrink-0 ${
        st() === "error" ? "animate-hd-shake" : st() === "idle" ? "animate-hd-breath" : ""
      } ${props.class ?? ""}`}
      style={{
        width: `${sz()}px`,
        height: `${sz()}px`,
        filter: "drop-shadow(0 2px 5px rgba(0, 0, 0, 0.48))",
      }}
      aria-hidden="true"
    >
      {/* Concentric voice-reactive pulse rings when Listening */}
      <Show when={st() === "listening"}>
        <span
          class="pointer-events-none absolute inset-[10%] rounded-full border border-hd-canopy/60 animate-hd-ring"
          style={{ transform: `scale(${ringScale()})` }}
        />
        <span
          class="pointer-events-none absolute inset-[10%] rounded-full border border-hd-canopy/30 animate-hd-ring"
          style={{ "animation-delay": "0.6s" }}
        />
      </Show>

      {/* Subtle expanding ring on Done */}
      <Show when={props.burst || st() === "done"}>
        <span class="pointer-events-none absolute inset-[12%] rounded-full border border-hd-landed/45 animate-hd-ring" />
      </Show>

      <svg viewBox="0 0 28 28" width={sz()} height={sz()} fill="none" class="overflow-visible">
        <defs>
          <linearGradient id={gradId()} x1="4" y1="4" x2="24" y2="24" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stop-color={stops()[0]} />
            <stop offset="100%" stop-color={stops()[1]} />
          </linearGradient>
        </defs>

        {/* Crisp white outer contrast rim */}
        <circle cx="14" cy="14" r="10.8" fill="rgba(255, 255, 255, 0.96)" />

        {/* Working: inverted white ring + solid emerald center dot */}
        <Show when={isInverted()}>
          <circle cx="14" cy="14" r="9.4" fill="#101113" />
          <circle cx="14" cy="14" r="6.4" fill={`url(#${gradId()})`} />
          <circle cx="14" cy="14" r="2.2" fill="rgba(255, 255, 255, 0.22)" />
        </Show>

        {/* Error / Done: solid colored disc inside white rim */}
        <Show when={isFilled()}>
          <circle cx="14" cy="14" r="9.2" fill={`url(#${gradId()})`} />
        </Show>

        {/* Idle / Listening / Thinking / Paused: colored ring + deep obsidian core */}
        <Show when={!isInverted() && !isFilled()}>
          <circle cx="14" cy="14" r="9.2" fill={`url(#${gradId()})`} />
          <circle cx="14" cy="14" r="5.0" fill="#0d0d0f" />
        </Show>

        {/* Thinking: rotating bright-mint progress arc on top of the ring */}
        <Show when={st() === "thinking"}>
          <g class="animate-hd-spin" style={{ "transform-origin": "14px 14px" }}>
            <circle
              cx="14"
              cy="14"
              r="7.1"
              stroke="rgba(236, 253, 245, 0.9)"
              stroke-width="2.4"
              stroke-linecap="round"
              stroke-dasharray="14 34"
            />
          </g>
        </Show>

        {/* Paused: double vertical pause bars inside the obsidian core */}
        <Show when={st() === "paused"}>
          <rect x="11.8" y="11.1" width="1.7" height="5.8" rx="0.7" fill="#cbe85c" />
          <rect x="14.5" y="11.1" width="1.7" height="5.8" rx="0.7" fill="#cbe85c" />
        </Show>

        {/* Error: bold exclamation glyph */}
        <Show when={st() === "error"}>
          <rect x="13" y="8.8" width="2" height="6.2" rx="1" fill="#ffffff" />
          <circle cx="14" cy="17.8" r="1.2" fill="#ffffff" />
        </Show>

        {/* Done: clean dark checkmark */}
        <Show when={st() === "done"}>
          <path
            d="M10.1 14.3L12.9 17.1L18.1 11.4"
            stroke="#04150a"
            stroke-width="2.3"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </Show>
      </svg>
    </div>
  );
}
