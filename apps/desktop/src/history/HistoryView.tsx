import { For, Show, createMemo, createSignal, onCleanup } from "solid-js";
import { ArrowLeft, Check, Search, X } from "lucide-solid";
import type { HistoryClockStep, HistoryItem, UiSnapshot } from "../shared/types";
import { SecondaryButton, StepGlyph } from "../shared/components/Primitives";

const CLOCK_NAMES = ["See", "Send", "Think", "Act", "App", "Check"] as const;
const CLOCK_COLORS = [
  "#52525b", // See (zinc)
  "#3f3f46", // Send (dim zinc)
  "#22c55e", // Think (emerald)
  "#4ade80", // Act (light emerald)
  "#10b981", // App (jade)
  "#059669", // Check (deep emerald)
] as const;

export function HistoryView(props: {
  snapshot: UiSnapshot;
  onReplay: (item: HistoryItem) => void;
  fullWindow?: boolean;
  onBackToSettings?: () => void;
}) {
  const [query, setQuery] = createSignal("");
  const [selectedId, setSelectedId] = createSignal<string | null>(
    props.snapshot.history[0]?.id ?? null,
  );
  const [copiedLog, setCopiedLog] = createSignal(false);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => {
    if (copyTimer) clearTimeout(copyTimer);
  });

  const filtered = createMemo(() => {
    const term = query().trim().toLowerCase();
    return term
      ? props.snapshot.history.filter((h) => h.title.toLowerCase().includes(term))
      : props.snapshot.history;
  });

  const groups = createMemo(() => {
    const order: Array<HistoryItem["dayGroup"]> = ["Today", "Yesterday", "Earlier"];
    return order
      .map((day) => ({ day, items: filtered().filter((h) => h.dayGroup === day) }))
      .filter((g) => g.items.length > 0);
  });

  const selected = createMemo(
    () => filtered().find((h) => h.id === selectedId()) ?? filtered()[0] ?? null,
  );

  const copyLog = (item: HistoryItem) => {
    const log = item.actions
      .map((a) => `${a.line}\t${(a.totalMs / 1000).toFixed(2)} s`)
      .join("\n");
    navigator.clipboard?.writeText(log).catch(() => {});
    setCopiedLog(true);
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => {
      copyTimer = undefined;
      setCopiedLog(false);
    }, 1500);
  };

  return (
    <div
      class={
        props.fullWindow
          ? "hd-popover-shell flex h-full w-full overflow-hidden text-hd-ink shadow-none"
          : "hd-popover-shell flex h-[520px] w-full max-w-[800px] overflow-hidden rounded-[20px] text-hd-ink"
      }
    >
      {/* Sidebar */}
      <aside class="flex w-[228px] shrink-0 flex-col border-r border-white/[0.06] bg-black/20">
        <Show when={props.onBackToSettings}>
          <div class="px-[10px] pt-[10px]">
            <button
              type="button"
              onClick={props.onBackToSettings}
              class="inline-flex h-[26px] items-center gap-1.5 rounded-[8px] px-2 text-[11px] font-medium text-hd-ink2 hover:bg-white/[0.06] hover:text-hd-ink transition-colors cursor-pointer"
            >
              <ArrowLeft class="h-3 w-3" />
              Back to Settings
            </button>
          </div>
        </Show>
        <div class="p-[10px]">
          <div class="relative">
            <Search class="pointer-events-none absolute left-2.5 top-1/2 h-[12px] w-[12px] -translate-y-1/2 text-hd-ink3" />
            <input
              type="text"
              aria-label="Search tasks"
              value={query()}
              onInput={(e) => setQuery(e.currentTarget.value)}
              placeholder="Search tasks"
              class="h-[28px] w-full rounded-[6px] border border-[var(--hd-hairline)] bg-hd-void pl-[26px] pr-2 text-[11px] text-hd-ink placeholder:text-hd-ink3 focus:border-hd-canopy focus:outline-none"
            />
          </div>
        </div>

        <div class="flex-1 overflow-y-auto px-[8px] pb-[10px] space-y-[12px]">
          <For each={groups()}>
            {(g) => (
              <div>
                <div class="px-[8px] pb-[4px] text-[9.5px] font-medium uppercase tracking-[0.06em] text-hd-ink3">
                  {g.day}
                </div>
                <div class="space-y-[2px]">
                  <For each={g.items}>
                    {(item) => {
                      const active = () => selected()?.id === item.id;
                      return (
                        <button
                          type="button"
                          aria-current={active() ? "true" : undefined}
                          onClick={() => setSelectedId(item.id)}
                          class={`flex h-[38px] w-full items-center gap-[8px] rounded-[10px] px-[9px] text-left transition-colors cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-hd-canopy/70 ${
                            active()
                              ? "bg-white/[0.1] text-hd-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.08)]"
                              : "text-hd-ink2 hover:bg-white/[0.05] hover:text-hd-ink"
                          }`}
                        >
                          <StepGlyph status={item.status === "done" ? "done" : "failed"} />
                          <div class="min-w-0 flex-1">
                            <div class="truncate text-[11px] font-medium leading-tight">
                              {item.title}
                            </div>
                            <div class="text-[9.5px] text-hd-ink3 leading-tight">
                              {item.timeLabel}
                            </div>
                          </div>
                          <span class="shrink-0 text-[10px] tabular-nums text-hd-ink3">
                            {item.durationLabel}
                          </span>
                        </button>
                      );
                    }}
                  </For>
                </div>
              </div>
            )}
          </For>
        </div>
      </aside>

      {/* Detail Pane */}
      <main class="min-h-0 flex-1 overflow-y-auto p-[22px]">
        <Show
          when={selected()}
          fallback={
            <div role="status" aria-live="polite" class="flex h-full items-center justify-center text-[12px] text-hd-ink3">
              {query().trim() ? "No tasks match your search" : "No tasks yet"}
            </div>
          }
        >
          {(item) => {
            const scale = () =>
              Math.max(
                1,
                ...item().actions.map((a) =>
                  Math.max(a.totalMs, a.clocks.reduce((sum, c) => sum + c, 0)),
                ),
              );
            const totalWaited = () =>
              item().actions.reduce((acc, a) => acc + (a.waitedMs ?? 0), 0);

            return (
              <div class="space-y-[14px]">
                <div>
                  <h2 class="text-[16px] font-semibold tracking-[-0.02em] text-hd-ink">
                    {item().title}
                  </h2>
                  <p class="mt-[3px] text-[11px] text-hd-ink3">
                    {item().timestampLabel} · {item().mode} · {item().actions.length} actions ·{" "}
                    {item().durationLabel}
                    <Show when={totalWaited() > 0}>
                      <span> · {(totalWaited() / 1000).toFixed(1)} s waiting</span>
                    </Show>
                  </p>
                </div>

                <Show when={item().notes && item().notes!.length > 0}>
                  <div class="rounded-[12px] bg-white/[0.04] p-[12px] text-[11.5px] text-hd-ink2 ring-1 ring-white/[0.06]">
                    {item().notes!.join(" ")}
                  </div>
                </Show>

                {/* 6-Clock Legend */}
                <div class="flex flex-wrap items-center gap-[12px]">
                  <For each={CLOCK_NAMES}>
                    {(name, i) => (
                      <span class="inline-flex items-center gap-[5px] text-[10px] text-hd-ink2">
                        <span
                          class="h-[7px] w-[7px] rounded-[2px]"
                          style={{ background: CLOCK_COLORS[i()] }}
                        />
                        {name}
                      </span>
                    )}
                  </For>
                  <span class="inline-flex items-center gap-[5px] text-[10px] text-hd-ink2">
                    <span class="hd-hatch h-[7px] w-[7px] rounded-[2px]" />
                    Waited
                  </span>
                </div>

                {/* Action rows */}
                <div class="divide-y divide-[var(--hd-hairline)] border-y border-[var(--hd-hairline)]">
                  <For each={item().actions}>
                    {(step, idx) => (
                      <ActionRow index={idx() + 1} step={step} scale={scale()} />
                    )}
                  </For>
                </div>

                {/* Actions */}
                <div class="flex items-center gap-[8px]">
                  <SecondaryButton
                    disabled={item().titleIsRedacted}
                    title={
                      item().titleIsRedacted
                        ? "Redacted typing request — nothing to replay."
                        : "Re-runs the task in Dry-run mode"
                    }
                    onClick={() => props.onReplay(item())}
                  >
                    Replay in Dry-run
                  </SecondaryButton>
                  <SecondaryButton onClick={() => copyLog(item())}>
                    {copiedLog() ? "Copied" : "Copy log"}
                  </SecondaryButton>
                </div>
              </div>
            );
          }}
        </Show>
      </main>
    </div>
  );
}

function ActionRow(props: { index: number; step: HistoryClockStep; scale: number }) {
  const segPct = (ms: number) => Math.max(0, Math.min(100, (ms / props.scale) * 100));

  return (
    <div
      class="flex items-center gap-[8px] py-[9px]"
      title={CLOCK_NAMES.map((n, i) => `${n} ${props.step.clocks[i]} ms`).join("  ")}
    >
      <span class="w-[14px] shrink-0 text-[10.5px] text-hd-ink3">{props.index}</span>

      <div class="w-[152px] min-w-0 shrink-0">
        <div class="truncate text-[10.5px] text-hd-ink">{props.step.line}</div>
        <div class="truncate text-[9.5px] text-hd-ink3">{props.step.text}</div>
      </div>

      <Show
        when={props.step.ok}
        fallback={<X class="h-[11px] w-[11px] shrink-0 stroke-[2.8] text-hd-cutaway" />}
      >
        <Check class="h-[11px] w-[11px] shrink-0 stroke-[2.8] text-hd-canopy" />
      </Show>

      <div class="flex min-w-[100px] max-w-[220px] flex-1 flex-col gap-[2px]">
        <div
          role="img"
          aria-label={`Timing breakdown: ${CLOCK_NAMES.map((n, i) => `${n} ${props.step.clocks[i]} milliseconds`).join(", ")}${
            (props.step.waitedMs ?? 0) > 0 ? `, waited ${props.step.waitedMs} milliseconds` : ""
          }`}
          class="flex h-[9px] w-full items-center gap-[1px] overflow-hidden"
        >
          <For each={props.step.clocks}>
            {(ms, i) => {
              const pct = () => segPct(ms);
              const waited = () => (i() === 3 ? props.step.waitedMs ?? 0 : 0);
              const waitPct = () =>
                pct() > 0 ? Math.min(100, (Math.max(0, waited()) / Math.max(1, ms)) * 100) : 0;
              return (
                <Show when={pct() > 0}>
                  <Show
                    when={waited() > 0}
                    fallback={
                      <span
                        class="h-full rounded-[1.5px]"
                        style={{ width: `${Math.max(0.8, pct())}%`, background: CLOCK_COLORS[i()] }}
                      />
                    }
                  >
                    <span
                      class="flex h-full items-center overflow-hidden rounded-[1.5px]"
                      style={{ width: `${Math.max(0.8, pct())}%` }}
                    >
                      <span
                        class="h-full"
                        style={{ width: `${Math.max(0, 100 - waitPct())}%`, background: CLOCK_COLORS[3] }}
                      />
                      <span class="hd-hatch h-full" style={{ width: `${waitPct()}%` }} />
                    </span>
                  </Show>
                </Show>
              );
            }}
          </For>
        </div>
        <Show when={(props.step.waitedMs ?? 0) > 0}>
          <span class="text-[9px] text-hd-hold">
            waited {((props.step.waitedMs ?? 0) / 1000).toFixed(1)} s
          </span>
        </Show>
      </div>

      <span class="ml-auto w-[48px] shrink-0 text-right text-[10.5px] font-semibold tabular-nums text-hd-ink">
        {(props.step.totalMs / 1000).toFixed(2)} s
      </span>
    </div>
  );
}
