import { For, Show, createMemo, createSignal } from "solid-js";
import { BookmarkPlus, Play, Search, Trash2 } from "lucide-solid";
import type { HistoryItem, UiSnapshot } from "../shared/types";
import { Badge, Button, SegmentedControl } from "../shared/components/Primitives";

type StatusFilter = "all" | "done" | "stopped" | "failed";

export function HistoryView(props: {
  snapshot: UiSnapshot;
  onReplay: (item: HistoryItem) => void;
  onSaveRoutine: (item: HistoryItem) => void;
  onClear: () => void;
}) {
  const [query, setQuery] = createSignal("");
  const [filter, setFilter] = createSignal<StatusFilter>("all");

  const filtered = createMemo(() => {
    const q = query().trim().replace(/\s+/g, " ").toLowerCase();
    return props.snapshot.history.filter((item) => {
      if (filter() !== "all" && item.status !== filter()) return false;
      if (!q) return true;
      return `${item.title} ${item.summary} ${item.mode}`.toLowerCase().includes(q);
    });
  });

  const toneFor = (st: HistoryItem["status"]) =>
    st === "done" ? "green" : st === "stopped" ? "warn" : "danger";

  return (
    <div class="hd-panel flex h-[540px] w-full max-w-[680px] flex-col overflow-hidden rounded-2xl text-hd-green-50">
      <header class="border-b border-[var(--hd-border)] px-5 py-4">
        <div class="flex items-center justify-between gap-3">
          <div>
            <h2 class="text-base font-semibold text-hd-green-50">Task History</h2>
            <p class="mt-0.5 text-xs text-hd-sage">
              Typed secrets are always redacted. Replays re-run the safety gate on every step.
            </p>
          </div>
          <Button size="sm" variant="ghost" onClick={props.onClear}>
            <Trash2 class="h-3.5 w-3.5" />
            Clear
          </Button>
        </div>

        <div class="mt-3.5 flex flex-col gap-2.5 sm:flex-row sm:items-center">
          <div class="relative flex-1">
            <Search class="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-hd-muted" />
            <input
              type="text"
              value={query()}
              onInput={(e) => setQuery(e.currentTarget.value)}
              placeholder="Search tasks…"
              class="w-full rounded-lg border border-[var(--hd-border)] bg-hd-black/90 py-1.5 pl-8 pr-3 text-xs text-hd-green-50 placeholder:text-hd-dim focus:border-hd-green-400/60 focus:outline-none"
            />
          </div>
          <div class="sm:w-[270px]">
            <SegmentedControl<StatusFilter>
              ariaLabel="Filter history by status"
              value={filter()}
              onChange={setFilter}
              options={[
                { value: "all", label: "All" },
                { value: "done", label: "Done" },
                { value: "stopped", label: "Stopped" },
                { value: "failed", label: "Failed" },
              ]}
            />
          </div>
        </div>
      </header>

      <div class="flex-1 overflow-y-auto p-4 space-y-2.5">
        <Show
          when={filtered().length > 0}
          fallback={
            <div class="flex h-full items-center justify-center text-xs text-hd-muted">
              No matching tasks found.
            </div>
          }
        >
          <For each={filtered()}>
            {(item) => (
              <div class="rounded-xl border border-[var(--hd-border)] bg-hd-black/75 p-3.5 hover:border-[var(--hd-border-strong)] transition-colors">
                <div class="flex items-start justify-between gap-3">
                  <div class="min-w-0">
                    <div class="flex flex-wrap items-center gap-2">
                      <span class="text-[13.5px] font-semibold text-hd-green-50">{item.title}</span>
                      <Badge tone={toneFor(item.status)}>{item.status}</Badge>
                      <Badge tone="muted">{item.mode}</Badge>
                      <Show when={item.origin === "model"}>
                        <Badge tone="muted">model-started</Badge>
                      </Show>
                    </div>
                    <p class="mt-1 text-xs text-hd-sage">{item.summary}</p>
                    <div class="mt-1.5 font-mono text-[10.5px] text-hd-muted">
                      {item.timestampLabel} · {item.stepsCount} steps · {item.durationLabel}
                    </div>
                  </div>
                  <div class="flex items-center gap-1.5 shrink-0">
                    <Show when={item.canSaveRoutine}>
                      <Button
                        size="sm"
                        variant="ghost"
                        title="Save as safe UIA routine"
                        onClick={() => props.onSaveRoutine(item)}
                      >
                        <BookmarkPlus class="h-3.5 w-3.5" />
                      </Button>
                    </Show>
                    <Button size="sm" variant="secondary" onClick={() => props.onReplay(item)}>
                      <Play class="h-3 w-3" />
                      Replay
                    </Button>
                  </div>
                </div>
              </div>
            )}
          </For>
        </Show>
      </div>
    </div>
  );
}
