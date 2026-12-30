/**
 * Overlay rendering constants, color normalization, and draw-limit enforcement
 * mirroring `crates/lines/src/draw.rs`.
 */
import type { DrawItem } from "../shared/types";

export const DRAW_LIMITS = {
  maxOverlayDraws: 24,
  maxOverlayKept: 8,
  maxStrokePoints: 40,
  maxPenPoints: 65, // 1 start point + 64 relative deltas
  minStepNumber: 1,
  maxStepNumber: 99,
  minWidthPt: 1,
  maxWidthPt: 24,
  maxTextChars: 120,
  maxCardChars: 600,
  maxAnswerChars: 4_000,
} as const;

const NAMED_COLORS: Record<string, string> = {
  red: "#ef4444",
  orange: "#f97316",
  amber: "#f59e0b",
  yellow: "#eab308",
  lime: "#84cc16",
  green: "#22c55e",
  teal: "#14b8a6",
  cyan: "#06b6d4",
  sky: "#0ea5e9",
  blue: "#3b82f6",
  indigo: "#6366f1",
  purple: "#a855f7",
  pink: "#ec4899",
  white: "#f4f4f5",
  black: "#18181b",
};

const DEFAULT_DRAW_COLOR = "#22c55e";

function clamp(v: number, lo: number, hi: number): number {
  if (!Number.isFinite(v)) return lo;
  return Math.max(lo, Math.min(hi, v));
}

/**
 * Resolves any of the 15 named draw colors or `#RGB` / `#RRGGBB` / `#RRGGBBAA`
 * hex strings into a canonical `#rrggbb` color, failing safe to `#22c55e`.
 */
export function resolveDrawColor(raw: string | undefined): string {
  if (!raw) return DEFAULT_DRAW_COLOR;
  const trimmed = raw.trim().toLowerCase();
  if (trimmed in NAMED_COLORS) return NAMED_COLORS[trimmed];

  if (/^#[0-9a-f]{3}$/.test(trimmed)) {
    const [, r, g, b] = trimmed;
    return `#${r}${r}${g}${g}${b}${b}`;
  }
  if (/^#[0-9a-f]{6}$/.test(trimmed)) {
    return trimmed;
  }
  if (/^#[0-9a-f]{8}$/.test(trimmed)) {
    return trimmed.slice(0, 7);
  }
  return DEFAULT_DRAW_COLOR;
}

/** Builds a valid `rgba(...)` fill string from any named or hex draw color. */
export function drawFillRgba(raw: string | undefined, alpha: number): string {
  const hex = resolveDrawColor(raw);
  const r = Number.parseInt(hex.slice(1, 3), 16);
  const g = Number.parseInt(hex.slice(3, 5), 16);
  const b = Number.parseInt(hex.slice(5, 7), 16);
  const a = clamp(alpha, 0, 1);
  return `rgba(${r}, ${g}, ${b}, ${a.toFixed(3)})`;
}

/** Safe SVG marker ID for a resolved `#rrggbb` color. */
export function arrowMarkerId(raw: string | undefined): string {
  return `hd-arrow-${resolveDrawColor(raw).slice(1)}`;
}

export function clampDrawWidth(raw: number | undefined, fallback: number): number {
  return clamp(raw ?? fallback, DRAW_LIMITS.minWidthPt, DRAW_LIMITS.maxWidthPt);
}

export function clampStepNumber(raw: number | undefined): number {
  return Math.round(clamp(raw ?? 1, DRAW_LIMITS.minStepNumber, DRAW_LIMITS.maxStepNumber));
}

export function clampDrawText(raw: string | undefined, kind: DrawItem["kind"]): string {
  if (!raw) return "";
  const max =
    kind === "answer"
      ? DRAW_LIMITS.maxAnswerChars
      : kind === "card"
        ? DRAW_LIMITS.maxCardChars
        : DRAW_LIMITS.maxTextChars;
  return raw.length > max ? `${raw.slice(0, max - 1)}…` : raw;
}

export function clampDrawPoints(
  points: Array<[number, number]> | undefined,
  kind: DrawItem["kind"],
): Array<[number, number]> {
  if (!points || points.length === 0) return [];
  const cap = kind === "stroke" ? DRAW_LIMITS.maxStrokePoints : DRAW_LIMITS.maxPenPoints;
  return points
    .slice(0, cap)
    .filter(([x, y]) => Number.isFinite(x) && Number.isFinite(y));
}

export interface EnforcedDrawResult {
  visible: DrawItem[];
  keptCount: number;
  evictedCount: number;
}

/**
 * Enforces `MAX_OVERLAY_KEPT` (8) and `MAX_OVERLAY_DRAWS` (24):
 * - If kept draws exceed 8, retains the newest 8 kept draws.
 * - If total visible draws exceed 24, evicts oldest non-kept draws first.
 */
export function enforceDrawLimits(drawings: readonly DrawItem[]): EnforcedDrawResult {
  // 1) Cap kept draws to the newest 8 while preserving order.
  const keptIndices: number[] = [];
  drawings.forEach((d, idx) => {
    if (d.keep) keptIndices.push(idx);
  });
  const dropIndices = new Set<number>();
  if (keptIndices.length > DRAW_LIMITS.maxOverlayKept) {
    const excessKept = keptIndices.length - DRAW_LIMITS.maxOverlayKept;
    for (let i = 0; i < excessKept; i++) {
      dropIndices.add(keptIndices[i]);
    }
  }

  // 2) Evict oldest non-kept draws until total <= 24.
  let remaining = drawings.length - dropIndices.size;
  if (remaining > DRAW_LIMITS.maxOverlayDraws) {
    for (let idx = 0; idx < drawings.length && remaining > DRAW_LIMITS.maxOverlayDraws; idx++) {
      if (dropIndices.has(idx) || drawings[idx].keep) continue;
      dropIndices.add(idx);
      remaining--;
    }
  }

  const visible: DrawItem[] = [];
  let keptCount = 0;
  drawings.forEach((d, idx) => {
    if (dropIndices.has(idx)) return;
    visible.push(d);
    if (d.keep) keptCount++;
  });

  return {
    visible,
    keptCount,
    evictedCount: dropIndices.size,
  };
}
