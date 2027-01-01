import { Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import type { AgentMode, CompanionState, UiSnapshot } from "../shared/types";
import type { DragPopoverDotResult, PopoverBoundsResult } from "../shared/ipc";
import { HellDiveMark } from "../shared/components/HellDiveMark";
import { PopoverView } from "../popover/PopoverView";

type GenieSide = "left" | "right";
type GeniePhase = "closed" | "expanding" | "open" | "closing";

export const GENIE_DURATION_MS = 420;
const DOT_SIZE_PX = 52;
const LOGO_SIZE_PX = 44;
const STAGE_EDGE_MARGIN = 14;
const PANEL_GAP_PX = 12;
const PANEL_WIDTH_PX = 372;
const DRAG_THRESHOLD_PX = 5;
const GENIE_SLICE_COUNT = 22;
const GENIE_SIPHON_LAG = 0.44;
const GENIE_MIN_NECK_SCALE = 0.03;

function clamp(v: number, lo: number, hi: number): number {
  return Math.max(lo, Math.min(hi, v));
}

function smootherstep(t: number): number {
  const c = clamp(t, 0, 1);
  return c * c * c * (c * (c * 6 - 15) + 10);
}

function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

function uniquifyCloneIds(root: HTMLElement, suffix: string): void {
  const idMap = new Map<string, string>();
  const grads = root.querySelectorAll("linearGradient[id], radialGradient[id]");
  for (let i = 0; i < grads.length; i++) {
    const el = grads[i];
    const oldId = el.getAttribute("id");
    if (!oldId) continue;
    const nextId = `${oldId}-g-${suffix}-${i}`;
    idMap.set(oldId, nextId);
    el.setAttribute("id", nextId);
  }
  if (idMap.size > 0) {
    const styled = root.querySelectorAll("[fill*='url(#'], [stroke*='url(#']");
    for (let i = 0; i < styled.length; i++) {
      const node = styled[i];
      for (const attr of ["fill", "stroke"]) {
        const val = node.getAttribute(attr);
        if (!val) continue;
        let updated = val;
        idMap.forEach((nextId, oldId) => {
          updated = updated.replaceAll(`url(#${oldId})`, `url(#${nextId})`);
        });
        if (updated !== val) node.setAttribute(attr, updated);
      }
    }
  }
  root.removeAttribute("id");
  const all = root.querySelectorAll("[id]");
  for (let i = 0; i < all.length; i++) {
    const el = all[i];
    const tag = el.tagName.toLowerCase();
    if (tag !== "lineargradient" && tag !== "radialgradient") {
      el.removeAttribute("id");
    }
  }
}

function companionStateForSnapshot(snapshot: UiSnapshot): CompanionState {
  if (snapshot.micActive) return "listening";
  if (snapshot.statusTone === "error") return "error";
  if (snapshot.statusTone === "paused") return "paused";
  if (snapshot.statusTone === "active") return "working";
  if (snapshot.statusTone === "waiting") return "thinking";
  return "idle";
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
  onExpandedChange?: (
    open: boolean,
  ) => Promise<PopoverBoundsResult | null | void> | PopoverBoundsResult | null | void;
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
    w: props.contained ? 860 : 464,
    h: props.contained ? 660 : 636,
  });
  const [dotPop, setDotPop] = createSignal(false);

  const isExpanded = () => phase() === "open" || phase() === "expanding";

  let stageRef: HTMLDivElement | null = null;
  let panelRef: HTMLDivElement | null = null;
  let meshHostRef: HTMLDivElement | null = null;
  let meshRaf = 0;
  let activeGenieG = props.initialOpen ? 1 : 0;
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

  const clearMesh = () => {
    if (meshRaf) {
      cancelAnimationFrame(meshRaf);
      meshRaf = 0;
    }
    if (meshHostRef) {
      meshHostRef.remove();
      meshHostRef = null;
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
      clearMesh();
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
    panelW: number;
    panelH: number;
    genieEdge: GenieSide;
  } => {
    const { w, h } = stageSize();
    const panelW = Math.min(PANEL_WIDTH_PX, Math.max(240, w - 24));
    const measuredH = panelRef?.offsetHeight ?? 0;
    const panelH = measuredH > 0 ? Math.min(measuredH, Math.max(260, h - 24)) : Math.min(440, Math.max(260, h - 24));
    const d = dotCoords();
    const dotCy = d.y + DOT_SIZE_PX / 2;

    const spaceLeft = d.x - 8;
    const spaceRight = w - (d.x + DOT_SIZE_PX) - 8;
    const openLeft = spaceLeft >= panelW + PANEL_GAP_PX || spaceLeft >= spaceRight;
    const genieEdge: GenieSide = openLeft ? "right" : "left";

    const left = openLeft
      ? clamp(d.x - PANEL_GAP_PX - panelW, 8, Math.max(8, w - panelW - 8))
      : clamp(d.x + DOT_SIZE_PX + PANEL_GAP_PX, 8, Math.max(8, w - panelW - 8));
    const top = clamp(dotCy - panelH / 2, 12, Math.max(12, h - panelH - 12));

    return { left, top, panelW, panelH, genieEdge };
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
   * True 22-slice liquid-funnel macOS Genie animation:
   * Captures a one-shot visual clone of the entire popped-out window, splits
   * it into seamless vertical strips sharing exact curved edge vertices, and
   * pours the whole UI into/out of the exact center of the bare logo dot.
   */
  const playGenieMesh = (expanding: boolean): Promise<boolean> => {
    const el = panelRef;
    const stage = stageRef;
    if (!el || !stage) return Promise.resolve(true);

    const token = ++animToken;
    const reduced = prefersReducedMotion();

    // Reduced-motion fallback: crisp 100 ms opacity fade.
    if (reduced) {
      clearMesh();
      el.style.visibility = "visible";
      const anim = el.animate(
        [{ opacity: expanding ? 0 : 1 }, { opacity: expanding ? 1 : 0 }],
        { duration: 100, easing: "ease-out", fill: "forwards" },
      );
      return anim.finished
        .then(() => {
          if (token !== animToken) return false;
          el.style.opacity = expanding ? "1" : "0";
          el.style.visibility = expanding ? "visible" : "hidden";
          activeGenieG = expanding ? 1 : 0;
          anim.cancel();
          return true;
        })
        .catch(() => false);
    }

    const startG = clamp(activeGenieG, 0, 1);
    const targetG = expanding ? 1 : 0;
    const span = Math.abs(targetG - startG);
    const duration = Math.max(90, Math.round(GENIE_DURATION_MS * Math.max(0.22, span)));

    clearMesh();

    const geom = panelGeometry();
    const d = dotCoords();
    const dotCx = d.x + DOT_SIZE_PX / 2;
    const dotCy = d.y + DOT_SIZE_PX / 2;
    const rectW = Math.max(1, el.offsetWidth || geom.panelW);
    const rectH = Math.max(1, el.offsetHeight || geom.panelH);
    const panelLeft = geom.left;
    const panelTop = geom.top;
    const panelCy = panelTop + rectH / 2;
    const sliceW = rectW / GENIE_SLICE_COUNT;

    const host = document.createElement("div");
    host.style.position = "absolute";
    host.style.inset = "0";
    host.style.pointerEvents = "none";
    host.style.zIndex = "25";
    host.style.filter = "drop-shadow(0 18px 34px rgba(0, 0, 0, 0.55))";
    host.setAttribute("aria-hidden", "true");

    const sourceNode = el.firstElementChild as HTMLElement | null;
    if (!sourceNode) return Promise.resolve(true);

    const slices: HTMLDivElement[] = [];
    for (let i = 0; i < GENIE_SLICE_COUNT; i++) {
      const slice = document.createElement("div");
      slice.className = "hd-genie-mesh-slice";
      slice.style.left = `${panelLeft}px`;
      slice.style.top = `${panelTop}px`;
      slice.style.width = `${rectW}px`;
      slice.style.height = `${rectH}px`;

      const x0 = Math.max(0, i * sliceW - 1.2);
      const x1 = Math.min(rectW, (i + 1) * sliceW + 1.2);
      slice.style.clipPath = `inset(0px ${(rectW - x1).toFixed(2)}px 0px ${x0.toFixed(2)}px)`;
      const midX = (i + 0.5) * sliceW;
      slice.style.transformOrigin = `${midX.toFixed(2)}px ${(rectH / 2).toFixed(2)}px`;

      const copy = sourceNode.cloneNode(true) as HTMLElement;
      uniquifyCloneIds(copy, `${token}-${i}`);
      // Flatten per-slice box-shadow so the host's single shadow wraps the funnel silhouette cleanly.
      copy.style.boxShadow = "0 0 0 1px rgba(255, 255, 255, 0.08)";
      copy.style.pointerEvents = "none";
      slice.appendChild(copy);
      host.appendChild(slice);
      slices.push(slice);
    }

    el.style.visibility = "hidden";
    el.style.opacity = "0";
    stage.appendChild(host);
    meshHostRef = host;

    const applyMeshFrame = (g: number) => {
      const edgeE: number[] = new Array(GENIE_SLICE_COUNT + 1);
      const edgeX: number[] = new Array(GENIE_SLICE_COUNT + 1);

      for (let k = 0; k <= GENIE_SLICE_COUNT; k++) {
        const edgeU = geom.genieEdge === "right" ? 1 - k / GENIE_SLICE_COUNT : k / GENIE_SLICE_COUNT;
        // Near edge (u=0) leads into the dot on collapse and trails out on expand.
        const delay = (1 - edgeU) * GENIE_SIPHON_LAG;
        const s = clamp((g - delay) / (1 - GENIE_SIPHON_LAG), 0, 1);
        const e = smootherstep(s);
        edgeE[k] = e;
        const restEdgeX = panelLeft + k * sliceW;
        edgeX[k] = dotCx + (restEdgeX - dotCx) * e;
      }

      for (let i = 0; i < GENIE_SLICE_COUNT; i++) {
        const eAvg = (edgeE[i] + edgeE[i + 1]) * 0.5;
        const xA = Math.min(edgeX[i], edgeX[i + 1]);
        const xB = Math.max(edgeX[i], edgeX[i + 1]);
        const midX = (i + 0.5) * sliceW;
        const curMidX = (xA + xB) * 0.5;
        const restMidX = panelLeft + midX;
        const tx = curMidX - restMidX;
        const ty = (dotCy - panelCy) * (1 - eAvg);
        const sx = Math.max(0.01, (xB - xA) / sliceW + 0.05);
        const sy = GENIE_MIN_NECK_SCALE + (1 - GENIE_MIN_NECK_SCALE) * eAvg;
        const opacity = clamp(eAvg / 0.14, 0, 1);

        const sl = slices[i];
        sl.style.transform = `translate3d(${tx.toFixed(2)}px, ${ty.toFixed(2)}px, 0) scale(${sx.toFixed(4)}, ${sy.toFixed(4)})`;
        sl.style.opacity = opacity.toFixed(3);
      }
    };

    applyMeshFrame(startG);

    return new Promise<boolean>((resolve) => {
      const startTime = performance.now();
      const step = (now: number) => {
        if (token !== animToken) {
          resolve(false);
          return;
        }
        const t = clamp((now - startTime) / duration, 0, 1);
        const easedT = expanding ? 1 - Math.pow(1 - t, 2.2) : Math.pow(t, 1.55);
        const g = startG + (targetG - startG) * easedT;
        activeGenieG = g;
        applyMeshFrame(g);

        if (t < 1) {
          meshRaf = requestAnimationFrame(step);
        } else {
          meshRaf = 0;
          activeGenieG = targetG;
          clearMesh();
          if (expanding) {
            el.style.visibility = "visible";
            el.style.opacity = "1";
          } else {
            el.style.visibility = "hidden";
            el.style.opacity = "0";
          }
          resolve(true);
        }
      };
      meshRaf = requestAnimationFrame(step);
    });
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
    setPhase("expanding");

    if (reversing && panelMounted()) {
      measureStage();
      const finished = await playGenieMesh(true);
      if (finished && myTransition === transitionToken) setPhase("open");
      return;
    }

    activeGenieG = 0;
    const res = await props.onExpandedChange?.(true);
    if (myTransition !== transitionToken) {
      if (res) void props.onExpandedChange?.(false);
      return;
    }
    if (res && typeof res.dotRelX === "number" && typeof res.dotRelY === "number") {
      setNativeDotRel({ x: res.dotRelX, y: res.dotRelY });
    }
    setPanelMounted(true);

    pendingRaf = requestAnimationFrame(() => {
      pendingRaf = 0;
      if (myTransition !== transitionToken) return;
      measureStage();
      void playGenieMesh(true).then((finished) => {
        if (finished && myTransition === transitionToken) setPhase("open");
      });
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
    if (cur === "open") activeGenieG = 1;
    setPhase("closing");

    if (!panelMounted()) {
      setPhase("closed");
      setNativeDotRel(null);
      await props.onExpandedChange?.(false);
      return;
    }

    const finished = await playGenieMesh(false);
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

  // Free drag-and-drop placement: logo stays strictly where released.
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
              "radial-gradient(ellipse 40% 35% at 50% 48%, rgba(34, 197, 94, 0.06), transparent 70%), radial-gradient(rgba(255, 255, 255, 0.05) 1px, transparent 1px)",
            "background-size": "100% 100%, 22px 22px",
          }}
        />
        <div class="pointer-events-none absolute left-4 top-4 flex items-center gap-2 text-[10.5px] text-hd-ink3">
          <span class="rounded-[5px] border border-[var(--hd-hairline)] bg-hd-void/80 px-2 py-0.5 font-medium tabular-nums text-hd-ink2">
            {Math.round(dotX() * 100)}%, {Math.round(dotY() * 100)}%
          </span>
          <span>Click logo for Genie funnel ({GENIE_DURATION_MS} ms) · Drag anywhere · Esc</span>
        </div>
      </Show>

      {/* Live popover mounts invisibly until the 22-slice Genie mesh finishes expanding. */}
      <Show when={panelMounted()}>
        <div
          ref={(el) => {
            panelRef = el;
          }}
          class="absolute"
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

      {/* Bare Floating Logo (zero circle border, zero backdrop box, zero square artifact) */}
      <button
        type="button"
        aria-label={isExpanded() ? "Collapse HellDive to logo" : "Open HellDive"}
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
        class={`hd-bare-logo-dot absolute flex items-center justify-center select-none touch-none transition-transform duration-150 ${
          dragging() ? "cursor-grabbing scale-95" : "cursor-pointer hover:scale-105"
        } ${dotPop() ? "animate-hd-dot-pop" : ""}`}
        style={{
          width: `${DOT_SIZE_PX}px`,
          height: `${DOT_SIZE_PX}px`,
          left: `${pos().x}px`,
          top: `${pos().y}px`,
          "z-index": 30,
        }}
      >
        <HellDiveMark
          size={LOGO_SIZE_PX}
          state={dotState()}
          micLevel={props.snapshot.micLevel}
          floating
        />
      </button>
    </div>
  );
}
