import { Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import type { AgentMode, CompanionState, UiSnapshot } from "../shared/types";
import type { DragPopoverDotResult, PopoverBoundsResult } from "../shared/ipc";
import { HellDiveMark } from "../shared/components/HellDiveMark";
import { PopoverView } from "../popover/PopoverView";

type GenieSide = "left" | "right";
type GeniePhase = "closed" | "expanding" | "open" | "closing";

export const GENIE_DURATION_MS = 420;
const DOT_SIZE_PX = 52;
const STAGE_EDGE_MARGIN = 14;
const PANEL_GAP_PX = 14;
const DRAG_THRESHOLD_PX = 5;
/** Distance from the panel's near edge to the exact center of the dot. */
const DOT_CENTER_PULL_PX = PANEL_GAP_PX + DOT_SIZE_PX / 2;

const EXPAND_BEZIER: readonly [number, number, number, number] = [0.22, 1, 0.36, 1];
const CLOSE_BEZIER: readonly [number, number, number, number] = [0.55, 0.06, 0.68, 0.19];

function bezierCss(b: readonly [number, number, number, number]): string {
  return `cubic-bezier(${b[0]}, ${b[1]}, ${b[2]}, ${b[3]})`;
}

function cubicBezierSample(t: number, p1: number, p2: number): number {
  const u = 1 - t;
  return 3 * u * u * t * p1 + 3 * u * t * t * p2 + t * t * t;
}

/** Evaluates y(x) for a monotonic CSS `cubic-bezier(x1, y1, x2, y2)` curve. */
function evalCubicBezier(x: number, b: readonly [number, number, number, number]): number {
  const target = clamp(x, 0, 1);
  if (target === 0 || target === 1) return target;
  let lo = 0;
  let hi = 1;
  let t = target;
  for (let i = 0; i < 12; i++) {
    t = (lo + hi) * 0.5;
    if (cubicBezierSample(t, b[0], b[2]) < target) lo = t;
    else hi = t;
  }
  return cubicBezierSample(t, b[1], b[3]);
}

/** Inverts a monotonic CSS `cubic-bezier(x1, y1, x2, y2)` curve to find x for target y. */
function invertCubicBezierY(y: number, b: readonly [number, number, number, number]): number {
  const target = clamp(y, 0, 1);
  if (target === 0 || target === 1) return target;
  let lo = 0;
  let hi = 1;
  let t = target;
  for (let i = 0; i < 12; i++) {
    t = (lo + hi) * 0.5;
    if (cubicBezierSample(t, b[1], b[3]) < target) lo = t;
    else hi = t;
  }
  return cubicBezierSample(t, b[0], b[2]);
}

function clamp(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v));
}

function easeOutCubic(t: number): number {
  return 1 - Math.pow(1 - t, 3);
}

function smoothstep(t: number): number {
  const c = clamp(t, 0, 1);
  return c * c * (3 - 2 * c);
}

function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

/**
 * Generates a curved macOS-style Genie funnel `clip-path: polygon(...)`.
 * Near full open (`p >= 0.99`), expands past the border box so the panel's
 * outer drop shadow never pops when `clip-path` is cleared at rest.
 */
function genieClipPolygon(genieEdge: GenieSide, progress: number, anchor: number): string {
  const p = clamp(progress, 0, 1);
  const a = clamp(anchor, 0.14, 0.86);
  const neckHalf = 0.04;
  // Smoothly widen margin past the box near completion to avoid shadow popping.
  const shadowBleed = p > 0.72 ? smoothstep((p - 0.72) / 0.28) * 18 : 0;

  const lengthReach = easeOutCubic(Math.min(1, p * 1.15));
  const farHalf = neckHalf + (0.5 - neckHalf) * smoothstep(Math.min(1, p * 1.35));
  const nearHalf = neckHalf + (0.5 - neckHalf) * smoothstep(Math.max(0, (p - 0.18) / 0.82));
  const samples = 7;

  const sideA: string[] = [];
  const sideB: string[] = [];

  for (let i = 0; i <= samples; i++) {
    const u = i / samples; // 0 = near dot, 1 = far edge
    const halfWidth = nearHalf + (farHalf - nearHalf) * smoothstep(u);
    const center = a + (0.5 - a) * smoothstep(u * Math.max(0.25, p));
    const low = clamp(center - halfWidth, 0, 1) * 100 - shadowBleed;
    const high = clamp(center + halfWidth, 0, 1) * 100 + shadowBleed;
    const depth = u * (lengthReach * 100 + shadowBleed);
    const x = genieEdge === "right" ? 100 + (i === 0 ? shadowBleed : 0) - depth : depth - (i === 0 ? shadowBleed : 0);
    sideA.push(`${x.toFixed(2)}% ${low.toFixed(2)}%`);
    sideB.push(`${x.toFixed(2)}% ${high.toFixed(2)}%`);
  }

  sideB.reverse();
  return `polygon(${[...sideA, ...sideB].join(", ")})`;
}

/**
 * Separate curves for expand vs collapse:
 * - Expand uses ease-out + a subtle `1.012` elastic settle.
 * - Collapse uses ease-in with **zero overshoot**, pouring cleanly into the
 *   exact center of the floating dot (`DOT_CENTER_PULL_PX`).
 */
function buildGenieKeyframes(genieEdge: GenieSide, anchor: number, expanding: boolean): Keyframe[] {
  const dir = genieEdge === "right" ? 1 : -1;
  const origin =
    genieEdge === "right"
      ? `100% ${(anchor * 100).toFixed(1)}%`
      : `0% ${(anchor * 100).toFixed(1)}%`;

  const rawSteps = expanding
    ? [
        { offset: 0, p: 0.01, sx: 0.12, sy: 0.12, opacity: 0 },
        { offset: 0.2, p: 0.22, sx: 0.42, sy: 0.34, opacity: 0.8 },
        { offset: 0.45, p: 0.52, sx: 0.74, sy: 0.7, opacity: 0.98 },
        { offset: 0.7, p: 0.82, sx: 0.96, sy: 0.97, opacity: 1 },
        { offset: 0.86, p: 0.97, sx: 1.012, sy: 1.01, opacity: 1 },
        { offset: 1, p: 1, sx: 1, sy: 1, opacity: 1 },
      ]
    : [
        { offset: 0, p: 1, sx: 1, sy: 1, opacity: 1 },
        { offset: 0.24, p: 0.76, sx: 0.92, sy: 0.9, opacity: 1 },
        { offset: 0.5, p: 0.46, sx: 0.68, sy: 0.58, opacity: 0.94 },
        { offset: 0.76, p: 0.18, sx: 0.34, sy: 0.26, opacity: 0.62 },
        { offset: 1, p: 0.01, sx: 0.1, sy: 0.1, opacity: 0 },
      ];

  return rawSteps.map((s) => {
    const pullX = DOT_CENTER_PULL_PX * (1 - s.p) * dir;
    const sx = Math.max(s.sx, s.p * 0.88 + 0.1);
    return {
      offset: s.offset,
      transformOrigin: origin,
      transform: `translate3d(${pullX.toFixed(1)}px, 0, 0) scale(${sx.toFixed(3)}, ${s.sy.toFixed(3)})`,
      clipPath: genieClipPolygon(genieEdge, s.p, anchor),
      opacity: s.opacity,
    };
  });
}

function companionStateForSnapshot(snapshot: UiSnapshot): CompanionState {
  if (snapshot.micActive) return "listening";
  if (snapshot.statusTone === "error") return "error";
  if (snapshot.statusTone === "paused") return "paused";
  if (snapshot.statusTone === "active") return "working";
  if (snapshot.statusTone === "waiting") return "thinking";
  return "idle";
}

function dotStatusRingColor(state: CompanionState): string {
  switch (state) {
    case "paused":
      return "rgba(181, 214, 69, 0.55)";
    case "error":
      return "rgba(229, 72, 77, 0.65)";
    case "listening":
    case "working":
    case "thinking":
      return "rgba(34, 197, 94, 0.55)";
    default:
      return "rgba(255, 255, 255, 0.16)";
  }
}

export interface FloatingDotShellProps {
  snapshot: UiSnapshot;
  /** `true` renders a free-drag simulated desktop stage (preview studio). */
  contained?: boolean;
  /** Override live companion state inside the dot (optional). */
  dotStateOverride?: CompanionState;
  initialOpen?: boolean;
  onDotPositionChange?: (dotX: number, dotY: number) => void;
  onDotDrag?: (
    collapsed: boolean,
    startDotX: number,
    startDotY: number,
    deltaX: number,
    deltaY: number,
  ) => Promise<DragPopoverDotResult | null>;
  onExpandedChange?: (open: boolean) => Promise<PopoverBoundsResult | null | void> | PopoverBoundsResult | null | void;
  onSubmit: (text: string, mode: AgentMode) => void;
  onStop: () => void;
  onModeChange: (mode: AgentMode) => void;
  onTargetChange: (exe: string | null) => void;
  onToggleLive: (on: boolean) => void;
  onToggleMic: () => void;
  onOpenSettings: () => void;
  onOpenHistory: () => void;
  onDismissAnswer?: () => void;
}

export function FloatingDotShell(props: FloatingDotShellProps) {
  const [phase, setPhase] = createSignal<GeniePhase>(props.initialOpen ? "open" : "closed");
  const [panelMounted, setPanelMounted] = createSignal(Boolean(props.initialOpen));
  const [dotX, setDotX] = createSignal<number>(clamp(props.snapshot.settings.dotX ?? 0.96, 0, 1));
  const [dotY, setDotY] = createSignal<number>(clamp(props.snapshot.settings.dotY ?? 0.78, 0, 1));
  const [nativeDotRel, setNativeDotRel] = createSignal<{ x: number; y: number } | null>(null);
  const [dragging, setDragging] = createSignal(false);
  const [dragPos, setDragPos] = createSignal<{ x: number; y: number } | null>(null);
  const [stageSize, setStageSize] = createSignal<{ w: number; h: number }>({
    w: props.contained ? 860 : 448,
    h: props.contained ? 660 : 636,
  });
  const [dotPop, setDotPop] = createSignal(false);

  const isExpanded = () => phase() === "open" || phase() === "expanding";

  let stageRef: HTMLDivElement | null = null;
  let panelRef: HTMLDivElement | null = null;
  let activeAnim: Animation | null = null;
  let activeAnimExpanding: boolean | null = null;
  let animToken = 0;
  let transitionToken = 0;
  let pendingRaf = 0;
  let dragRaf = 0;
  let dotPopRaf = 0;
  let dotPopTimer: ReturnType<typeof setTimeout> | undefined;
  let nativeDragInFlight = false;
  let nativeDragToken = 0;
  let queuedNativeDelta: { dx: number; dy: number } | null = null;
  let lastNativeDragResult: DragPopoverDotResult | null = null;

  createEffect(() => {
    if (dragging()) return;
    if (typeof props.snapshot.settings.dotX === "number") {
      setDotX(clamp(props.snapshot.settings.dotX, 0, 1));
    }
    if (typeof props.snapshot.settings.dotY === "number") {
      setDotY(clamp(props.snapshot.settings.dotY, 0, 1));
    }
  });

  const measureStage = () => {
    if (!stageRef) return;
    const rect = stageRef.getBoundingClientRect();
    if (rect.width > 0 && rect.height > 0) {
      setStageSize({ w: rect.width, h: rect.height });
    }
  };

  onMount(() => {
    measureStage();
    const ro = new ResizeObserver(measureStage);
    if (stageRef) ro.observe(stageRef);

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && (phase() === "open" || phase() === "expanding")) {
        e.stopPropagation();
        void collapse();
      }
    };
    window.addEventListener("keydown", onKeyDown);

    onCleanup(() => {
      ro.disconnect();
      window.removeEventListener("keydown", onKeyDown);
      if (pendingRaf) cancelAnimationFrame(pendingRaf);
      if (dragRaf) cancelAnimationFrame(dragRaf);
      if (dotPopRaf) cancelAnimationFrame(dotPopRaf);
      if (dotPopTimer) clearTimeout(dotPopTimer);
      activeAnim?.cancel();
    });
  });

  const dotCoords = (): { x: number; y: number } => {
    const dp = dragPos();
    if (dp) return dp;
    const { w, h } = stageSize();

    if (!props.contained) {
      if (phase() === "closed" || (!panelMounted() && !nativeDotRel())) {
        return { x: (w - DOT_SIZE_PX) / 2, y: (h - DOT_SIZE_PX) / 2 };
      }
      const rel = nativeDotRel();
      if (rel) return { x: rel.x, y: rel.y };
      const x = dotX() >= 0.5 ? w - STAGE_EDGE_MARGIN - DOT_SIZE_PX : STAGE_EDGE_MARGIN;
      const y = clamp(
        dotY() * Math.max(0, h - DOT_SIZE_PX - STAGE_EDGE_MARGIN * 2) + STAGE_EDGE_MARGIN,
        STAGE_EDGE_MARGIN,
        h - STAGE_EDGE_MARGIN - DOT_SIZE_PX,
      );
      return { x, y };
    }

    const availX = Math.max(0, w - DOT_SIZE_PX - STAGE_EDGE_MARGIN * 2);
    const availY = Math.max(0, h - DOT_SIZE_PX - STAGE_EDGE_MARGIN * 2);
    return {
      x: STAGE_EDGE_MARGIN + clamp(dotX(), 0, 1) * availX,
      y: STAGE_EDGE_MARGIN + clamp(dotY(), 0, 1) * availY,
    };
  };

  const panelGeometry = (): {
    left: number;
    top: number;
    anchor: number;
    genieEdge: GenieSide;
  } => {
    const { w, h } = stageSize();
    const panelW = Math.min(368, Math.max(240, w - 24));
    const panelH = Math.min(560, Math.max(300, h - 24));
    const d = dotCoords();
    const dotCy = d.y + DOT_SIZE_PX / 2;

    const spaceLeft = d.x - 8;
    const spaceRight = w - (d.x + DOT_SIZE_PX) - 8;
    const openLeft = spaceLeft >= panelW + PANEL_GAP_PX || spaceLeft >= spaceRight;
    const genieEdge: GenieSide = openLeft ? "right" : "left";

    const left = openLeft
      ? clamp(d.x - PANEL_GAP_PX - panelW, 8, Math.max(8, w - panelW - 8))
      : clamp(d.x + DOT_SIZE_PX + PANEL_GAP_PX, 8, Math.max(8, w - panelW - 8));
    const top = clamp(dotCy - panelH / 2, 8, Math.max(8, h - panelH - 8));
    const anchor = clamp((dotCy - top) / panelH, 0.14, 0.86);

    return { left, top, anchor, genieEdge };
  };

  const triggerDotPop = () => {
    if (dotPopRaf) cancelAnimationFrame(dotPopRaf);
    if (dotPopTimer) clearTimeout(dotPopTimer);
    setDotPop(false);
    dotPopRaf = requestAnimationFrame(() => {
      dotPopRaf = 0;
      setDotPop(true);
      dotPopTimer = setTimeout(() => {
        dotPopTimer = undefined;
        setDotPop(false);
      }, 240);
    });
  };

  /**
   * Computes the mirrored start time fraction `[0..1]` on the target curve
   * so interrupting an asymmetric ease-out/ease-in mid-flight preserves visual progress.
   */
  const mirroredResumeFraction = (targetExpanding: boolean): number | undefined => {
    if (!activeAnim || activeAnimExpanding === null) return undefined;
    const dur = prefersReducedMotion() ? 100 : GENIE_DURATION_MS;
    const ct = Number(activeAnim.currentTime ?? 0);
    if (!Number.isFinite(ct) || dur <= 0) return undefined;
    const rawFrac = clamp(ct / dur, 0, 1);
    if (prefersReducedMotion()) return 1 - rawFrac;

    const srcBezier = activeAnimExpanding ? EXPAND_BEZIER : CLOSE_BEZIER;
    const dstBezier = targetExpanding ? EXPAND_BEZIER : CLOSE_BEZIER;
    const srcEased = evalCubicBezier(rawFrac, srcBezier);
    return invertCubicBezierY(1 - srcEased, dstBezier);
  };

  /**
   * Plays Genie expand or collapse. If reversing a live mid-flight animation,
   * resumes from the curve-inverted timestamp so it never snaps back to 0/1.
   */
  const runGenie = (expanding: boolean, resumeFromFraction?: number): Promise<boolean> => {
    const el = panelRef;
    if (!el) return Promise.resolve(true);

    activeAnim?.cancel();
    const token = ++animToken;
    const { anchor, genieEdge } = panelGeometry();
    const reduced = prefersReducedMotion();
    const duration = reduced ? 100 : GENIE_DURATION_MS;

    const keyframes: Keyframe[] = reduced
      ? [{ opacity: expanding ? 0 : 1 }, { opacity: expanding ? 1 : 0 }]
      : buildGenieKeyframes(genieEdge, anchor, expanding);

    el.style.visibility = "visible";
    const anim = el.animate(keyframes, {
      duration,
      easing: reduced ? "ease-out" : bezierCss(expanding ? EXPAND_BEZIER : CLOSE_BEZIER),
      fill: "forwards",
    });

    if (resumeFromFraction !== undefined) {
      anim.currentTime = clamp(resumeFromFraction, 0, 1) * duration;
    }
    activeAnim = anim;
    activeAnimExpanding = expanding;

    return anim.finished
      .then(() => {
        if (token !== animToken) return false;
        if (expanding) {
          el.style.clipPath = "none";
          el.style.transform = "none";
          el.style.opacity = "1";
          anim.cancel();
        }
        activeAnim = null;
        activeAnimExpanding = null;
        return true;
      })
      .catch(() => false);
  };

  const expand = async () => {
    const cur = phase();
    if (cur === "open" || cur === "expanding") return;

    const myTransition = ++transitionToken;
    if (pendingRaf) {
      cancelAnimationFrame(pendingRaf);
      pendingRaf = 0;
    }

    triggerDotPop();
    const reversing = cur === "closing";
    const resumeFrac = reversing ? mirroredResumeFraction(true) : undefined;
    setPhase("expanding");

    if (reversing && panelMounted()) {
      measureStage();
      const finished = await runGenie(true, resumeFrac);
      if (finished && myTransition === transitionToken) setPhase("open");
      return;
    }

    const res = await props.onExpandedChange?.(true);
    if (myTransition !== transitionToken) {
      if (res) void props.onExpandedChange?.(false);
      return;
    }
    if (res && typeof res.dotRelX === "number" && typeof res.dotRelY === "number") {
      setNativeDotRel({ x: res.dotRelX, y: res.dotRelY });
    }
    setPanelMounted(true);

    pendingRaf = requestAnimationFrame(async () => {
      pendingRaf = 0;
      if (myTransition !== transitionToken) return;
      measureStage();
      const finished = await runGenie(true, resumeFrac);
      if (finished && myTransition === transitionToken) setPhase("open");
    });
  };

  const collapse = async () => {
    const cur = phase();
    if (cur === "closed" || cur === "closing") return;

    const myTransition = ++transitionToken;
    if (pendingRaf) {
      cancelAnimationFrame(pendingRaf);
      pendingRaf = 0;
    }

    triggerDotPop();
    const resumeFrac = cur === "expanding" && panelMounted() ? mirroredResumeFraction(false) : undefined;
    setPhase("closing");

    if (!panelMounted()) {
      setPhase("closed");
      setNativeDotRel(null);
      await props.onExpandedChange?.(false);
      return;
    }

    const finished = await runGenie(false, resumeFrac);
    if (!finished || myTransition !== transitionToken) return;

    setPhase("closed");
    setPanelMounted(false);
    setNativeDotRel(null);
    await props.onExpandedChange?.(false);
  };

  const toggleOpen = () => {
    const cur = phase();
    if (cur === "open" || cur === "expanding") {
      void collapse();
    } else {
      void expand();
    }
  };

  // Free drag-and-drop placement: dot stays strictly where released.
  let pointerStart: {
    px: number;
    py: number;
    sx: number;
    sy: number;
    dx: number;
    dy: number;
    startDotX: number;
    startDotY: number;
    collapsed: boolean;
    moved: boolean;
  } | null = null;

  const flushNativeDrag = () => {
    dragRaf = 0;
    const start = pointerStart;
    const queued = queuedNativeDelta;
    if (!start || !queued || !props.onDotDrag || nativeDragInFlight) return;

    queuedNativeDelta = null;
    nativeDragInFlight = true;
    const token = nativeDragToken;

    void props
      .onDotDrag(start.collapsed, start.startDotX, start.startDotY, queued.dx, queued.dy)
      .then((res) => {
        if (res && token === nativeDragToken) {
          lastNativeDragResult = res;
          setDotX(res.dotX);
          setDotY(res.dotY);
          if (!start.collapsed) {
            setNativeDotRel({ x: res.dotRelX, y: res.dotRelY });
          }
        }
      })
      .finally(() => {
        nativeDragInFlight = false;
        if (token === nativeDragToken && queuedNativeDelta && pointerStart) {
          if (!dragRaf) dragRaf = requestAnimationFrame(flushNativeDrag);
        }
      });
  };

  const onDotPointerDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    const current = dotCoords();
    pointerStart = {
      px: e.clientX,
      py: e.clientY,
      sx: e.screenX,
      sy: e.screenY,
      dx: current.x,
      dy: current.y,
      startDotX: dotX(),
      startDotY: dotY(),
      collapsed: phase() === "closed",
      moved: false,
    };
    queuedNativeDelta = null;
    lastNativeDragResult = null;
    nativeDragToken++;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  };

  const onDotPointerMove = (e: PointerEvent) => {
    if (!pointerStart) return;
    const dx = props.contained ? e.clientX - pointerStart.px : e.screenX - pointerStart.sx;
    const dy = props.contained ? e.clientY - pointerStart.py : e.screenY - pointerStart.sy;
    if (!pointerStart.moved && Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) return;
    pointerStart.moved = true;

    if (!props.contained) {
      if (!props.onDotDrag || phase() === "expanding" || phase() === "closing") return;
      setDragging(true);
      queuedNativeDelta = { dx, dy };
      if (!dragRaf) dragRaf = requestAnimationFrame(flushNativeDrag);
      return;
    }

    setDragging(true);
    const { w, h } = stageSize();
    const nx = clamp(pointerStart.dx + dx, STAGE_EDGE_MARGIN, w - STAGE_EDGE_MARGIN - DOT_SIZE_PX);
    const ny = clamp(pointerStart.dy + dy, STAGE_EDGE_MARGIN, h - STAGE_EDGE_MARGIN - DOT_SIZE_PX);
    setDragPos({ x: nx, y: ny });
  };

  const finishPointerDrag = (e: PointerEvent, cancelled: boolean) => {
    const start = pointerStart;
    if (!start) return;
    const moved = start.moved;
    const { w, h } = stageSize();
    const finalPos = dragPos();
    const finalDx = props.contained ? e.clientX - start.px : e.screenX - start.sx;
    const finalDy = props.contained ? e.clientY - start.py : e.screenY - start.sy;
    const prevResult = lastNativeDragResult;
    const token = ++nativeDragToken;
    pointerStart = null;
    queuedNativeDelta = null;
    lastNativeDragResult = null;
    if (dragRaf) {
      cancelAnimationFrame(dragRaf);
      dragRaf = 0;
    }

    try {
      (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
    } catch {
      // Capture may already have been released.
    }

    if (!moved) {
      setDragging(false);
      setDragPos(null);
      if (!cancelled) toggleOpen();
      return;
    }

    if (props.contained && finalPos) {
      const availX = Math.max(1, w - DOT_SIZE_PX - STAGE_EDGE_MARGIN * 2);
      const availY = Math.max(1, h - DOT_SIZE_PX - STAGE_EDGE_MARGIN * 2);
      const nextX = clamp((finalPos.x - STAGE_EDGE_MARGIN) / availX, 0, 1);
      const nextY = clamp((finalPos.y - STAGE_EDGE_MARGIN) / availY, 0, 1);

      setDotX(nextX);
      setDotY(nextY);
      setDragPos(null);
      setDragging(false);
      props.onDotPositionChange?.(nextX, nextY);
      return;
    }

    if (!props.contained && props.onDotDrag && phase() !== "expanding" && phase() !== "closing") {
      if (cancelled) {
        setDragging(false);
        setDragPos(null);
        if (prevResult) props.onDotPositionChange?.(prevResult.dotX, prevResult.dotY);
        return;
      }

      void props
        .onDotDrag(start.collapsed, start.startDotX, start.startDotY, finalDx, finalDy)
        .then((res) => {
          const finalRes = res ?? prevResult;
          if (finalRes && token === nativeDragToken) {
            setDotX(finalRes.dotX);
            setDotY(finalRes.dotY);
            if (!start.collapsed) {
              setNativeDotRel({ x: finalRes.dotRelX, y: finalRes.dotRelY });
            }
            props.onDotPositionChange?.(finalRes.dotX, finalRes.dotY);
          }
        })
        .finally(() => {
          if (token === nativeDragToken) {
            setDragging(false);
            setDragPos(null);
          }
        });
      return;
    }

    setDragging(false);
    setDragPos(null);
  };

  const onDotPointerUp = (e: PointerEvent) => finishPointerDrag(e, false);
  const onDotPointerCancel = (e: PointerEvent) => finishPointerDrag(e, true);

  const dotState = () => props.dotStateOverride ?? companionStateForSnapshot(props.snapshot);
  const pos = () => dotCoords();
  const geom = () => panelGeometry();

  return (
    <div
      ref={(el) => {
        stageRef = el;
      }}
      class={
        props.contained
          ? "relative h-[660px] w-full max-w-[860px] overflow-hidden rounded-[12px] border border-[var(--hd-hairline-strong)] bg-hd-sunken select-none"
          : "relative h-screen w-screen overflow-hidden bg-transparent select-none"
      }
      onClick={(e) => {
        if (e.target === e.currentTarget && isExpanded()) {
          void collapse();
        }
      }}
    >
      <Show when={props.contained}>
        <div
          class="pointer-events-none absolute inset-0"
          style={{
            "background-image":
              "radial-gradient(ellipse 40% 35% at 50% 48%, rgba(34, 197, 94, 0.05), transparent 70%), radial-gradient(rgba(255, 255, 255, 0.05) 1px, transparent 1px)",
            "background-size": "100% 100%, 22px 22px",
          }}
        />
        <div class="pointer-events-none absolute left-4 top-4 flex items-center gap-2 text-[10.5px] text-hd-ink3">
          <span class="rounded-[5px] border border-[var(--hd-hairline)] bg-hd-void/80 px-2 py-0.5 font-medium tabular-nums text-hd-ink2">
            {Math.round(dotX() * 100)}%, {Math.round(dotY() * 100)}%
          </span>
          <span>Click dot to Genie ({GENIE_DURATION_MS} ms) · Drag anywhere · Esc to collapse</span>
        </div>
      </Show>

      {/* Starts hidden until WAAPI attaches on the next rAF (prevents 1-frame flash). */}
      <Show when={panelMounted()}>
        <div
          ref={(el) => {
            panelRef = el;
          }}
          class="absolute will-change-[transform,clip-path,opacity]"
          style={{
            left: `${geom().left}px`,
            top: `${geom().top}px`,
            "z-index": 20,
            visibility: props.initialOpen ? "visible" : "hidden",
            opacity: props.initialOpen ? 1 : 0,
          }}
        >
          <PopoverView
            snapshot={props.snapshot}
            onSubmit={props.onSubmit}
            onStop={props.onStop}
            onModeChange={props.onModeChange}
            onTargetChange={props.onTargetChange}
            onToggleLive={props.onToggleLive}
            onToggleMic={props.onToggleMic}
            onOpenSettings={props.onOpenSettings}
            onOpenHistory={props.onOpenHistory}
            onDismissAnswer={props.onDismissAnswer}
          />
        </div>
      </Show>

      {/* Floating Persistent Dot */}
      <button
        type="button"
        aria-label={isExpanded() ? "Collapse HellDive to dot" : "Open HellDive"}
        aria-expanded={isExpanded()}
        title={isExpanded() ? "Collapse HellDive (Esc)" : `Open HellDive (${props.snapshot.statusLabel})`}
        onPointerDown={onDotPointerDown}
        onPointerMove={onDotPointerMove}
        onPointerUp={onDotPointerUp}
        onPointerCancel={onDotPointerCancel}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            toggleOpen();
          }
        }}
        class={`hd-floating-surface absolute flex items-center justify-center rounded-full border transition-[box-shadow,border-color] select-none touch-none ${
          dragging() ? "cursor-grabbing" : "cursor-pointer"
        } ${dotPop() ? "animate-hd-dot-pop" : ""} hover:border-hd-canopy/60`}
        style={{
          width: `${DOT_SIZE_PX}px`,
          height: `${DOT_SIZE_PX}px`,
          left: `${pos().x}px`,
          top: `${pos().y}px`,
          "border-color": isExpanded() ? "rgba(34, 197, 94, 0.55)" : dotStatusRingColor(dotState()),
          "z-index": 30,
        }}
      >
        <HellDiveMark size={28} state={dotState()} micLevel={props.snapshot.micLevel} />
      </button>
    </div>
  );
}
