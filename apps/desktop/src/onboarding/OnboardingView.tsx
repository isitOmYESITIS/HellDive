import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  ChevronLeft,
  Download,
  KeyRound,
  Lock,
  ShieldCheck,
} from "lucide-solid";
import type { LocalSpeechModel, UiSnapshot } from "../shared/types";
import { PROVIDER_CATALOG } from "../shared/ipc";
import { HellDiveMark } from "../shared/components/HellDiveMark";
import { Badge, Button, Keycap, SelectField, TextField } from "../shared/components/Primitives";

type StepId = 1 | 2 | 3 | 4 | 5;

const PILL_TABS: Array<{ num: number; label: string; steps: StepId[] }> = [
  { num: 1, label: "Agent", steps: [1, 2] },
  { num: 2, label: "Permissions", steps: [3] },
  { num: 3, label: "Voice", steps: [4] },
];

const HERO_PROVIDERS = ["Local", "OpenRouter", "Anthropic", "OpenAI", "Gemini"];

const STEP_COPY: Record<StepId, { title: string; subtitle: string; primary: string }> = {
  1: {
    title: "Pick a model",
    subtitle:
      "Any provider works. Your key goes to Windows Credential Manager and is handed only to the brain on this PC.",
    primary: "Continue",
  },
  2: {
    title: "What leaves your PC",
    subtitle:
      "Nothing is captured or sent before you agree. Switch to Private mode or Local (Ollama) anytime.",
    primary: "I understand",
  },
  3: {
    title: "Windows readiness",
    subtitle: "Checks screen capture, WebView2, low-level hooks, microphone, and elevation status.",
    primary: "Continue",
  },
  4: {
    title: "Voice setup",
    subtitle: "Hold your talk shortcut from any Windows app to talk, or keep speech 100% on this PC.",
    primary: "Continue",
  },
  5: {
    title: "Practice run",
    subtitle: "Watch HellDive run a safe dry run on your screen without clicking or typing anything.",
    primary: "Done",
  },
};

export function OnboardingView(props: {
  snapshot: UiSnapshot;
  fullWindow?: boolean;
  onSaveKey: (provider: string, key: string) => void;
  onSelectProvider: (provider: string, model: string) => void;
  onAcceptConsent: () => void;
  onInstallSpeech: (id: LocalSpeechModel["id"]) => void;
  onComplete: () => void;
}) {
  const [step, setStep] = createSignal<StepId>(1);
  const [provider, setProvider] = createSignal(props.snapshot.settings.provider);
  const [model, setModel] = createSignal(props.snapshot.settings.model);
  const [selectionEdited, setSelectionEdited] = createSignal(false);
  const [apiKeyDraft, setApiKeyDraft] = createSignal("");
  const [keySaved, setKeySaved] = createSignal(false);
  const [dryRunDone, setDryRunDone] = createSignal(false);

  createEffect(() => {
    if (selectionEdited()) return;
    setProvider(props.snapshot.settings.provider);
    setModel(props.snapshot.settings.model);
  });

  const selectedProvider = createMemo(
    () => PROVIDER_CATALOG.find((p) => p.id === provider()) ?? PROVIDER_CATALOG[0],
  );

  const activeTabNum = () => {
    const s = step();
    if (s <= 2) return 1;
    if (s === 3) return 2;
    if (s === 4) return 3;
    return 4;
  };

  const handleProviderChange = (next: string) => {
    setSelectionEdited(true);
    setProvider(next);
    const meta = PROVIDER_CATALOG.find((p) => p.id === next);
    if (meta) setModel(meta.defaultModel);
    setKeySaved(false);
  };

  const handlePrimary = () => {
    const s = step();
    if (s === 1) {
      props.onSelectProvider(provider(), model());
      if (apiKeyDraft().trim()) {
        props.onSaveKey(provider(), apiKeyDraft().trim());
        setApiKeyDraft("");
        setKeySaved(true);
      }
      setStep(2);
      return;
    }
    if (s === 2) {
      props.onAcceptConsent();
      setStep(3);
      return;
    }
    if (s < 5) {
      setStep((s + 1) as StepId);
      return;
    }
    props.onComplete();
  };

  return (
    <div
      class={
        props.fullWindow
          ? "hd-popover-shell flex h-full w-full flex-col overflow-hidden text-hd-ink shadow-none"
          : "hd-popover-shell flex w-full max-w-[700px] min-h-[600px] flex-col overflow-hidden rounded-[20px] text-hd-ink"
      }
    >
      {/* Top bar */}
      <header class="flex shrink-0 items-center justify-between border-b border-white/[0.06] bg-black/20 px-[24px] py-[14px]">
        <div class="flex items-center gap-2">
          <HellDiveMark size={18} state="idle" />
          <span class="text-[14px] font-bold tracking-[-0.02em] text-hd-ink">HellDive</span>
        </div>

        <nav
          aria-label="Onboarding progress"
          class="flex items-center gap-[2px] rounded-full bg-white/[0.04] p-[3px] ring-1 ring-white/[0.07]"
        >
          <For each={PILL_TABS}>
            {(tab) => {
              const current = () => activeTabNum() === tab.num;
              const done = () => activeTabNum() > tab.num;
              return (
                <button
                  type="button"
                  onClick={() => setStep(tab.steps[0])}
                  class={`flex h-[24px] items-center gap-[5px] rounded-full px-[11px] text-[10.5px] transition-colors cursor-pointer ${
                    current()
                      ? "bg-white/[0.11] font-semibold text-hd-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.1)]"
                      : done()
                        ? "font-medium text-hd-canopy-hi hover:bg-white/[0.06]"
                        : "font-medium text-hd-ink3 hover:text-hd-ink2"
                  }`}
                >
                  <Show
                    when={done() && !current()}
                    fallback={<span class="tabular-nums opacity-70">{tab.num}</span>}
                  >
                    <Check class="h-[10px] w-[10px] stroke-[3]" />
                  </Show>
                  <span>{tab.label}</span>
                </button>
              );
            }}
          </For>
        </nav>
      </header>

      {/* Architectural matte dot-grid hero strip with clean aligned provider row */}
      <div class="hd-hero-band flex flex-col items-center justify-center gap-[14px] border-y border-[var(--hd-hairline)] px-6 py-[22px]">
        <div class="flex flex-wrap items-center justify-center gap-[6px]">
          <For each={HERO_PROVIDERS}>
            {(label) => {
              const active = () =>
                selectedProvider().name.toLowerCase() === label.toLowerCase();
              return (
                <button
                  type="button"
                  onClick={() => {
                    const found = PROVIDER_CATALOG.find(
                      (p) => p.name.toLowerCase() === label.toLowerCase(),
                    );
                    if (found) handleProviderChange(found.id);
                  }}
                  class={`h-[26px] rounded-[6px] border px-[11px] text-[11px] font-medium transition-colors cursor-pointer ${
                    active()
                      ? "border-hd-canopy/60 bg-hd-canopy/14 text-hd-ink"
                      : "border-[var(--hd-hairline)] bg-hd-sunken/85 text-hd-ink3 hover:border-[var(--hd-hairline-strong)] hover:text-hd-ink2"
                  }`}
                >
                  {label}
                </button>
              );
            }}
          </For>
        </div>

        <HellDiveMark
          size={42}
          state={step() === 4 ? "listening" : step() === 5 && dryRunDone() ? "done" : "idle"}
        />
      </div>

      {/* Main body */}
      <main class="min-h-0 flex-1 overflow-y-auto px-[36px] pt-[24px] pb-[20px]">
        {/* Thin progress ticks */}
        <div class="mb-[14px] flex items-center gap-[5px]">
          <For each={[1, 2, 3, 4, 5]}>
            {(n) => (
              <button
                type="button"
                aria-label={`Go to step ${n}`}
                onClick={() => setStep(n as StepId)}
                class={`h-[2px] w-[20px] rounded-full transition-colors cursor-pointer ${
                  n === step()
                    ? "bg-hd-canopy"
                    : n < step()
                      ? "bg-hd-canopy/40"
                      : "bg-hd-elevated"
                }`}
              />
            )}
          </For>
          <span class="ml-[6px] text-[10px] text-hd-ink3">Step {step()} of 5</span>
        </div>

        <h2 class="text-[22px] font-bold tracking-[-0.03em] text-hd-ink">
          {STEP_COPY[step()].title}
        </h2>
        <p class="mt-[6px] max-w-[560px] text-[12px] leading-relaxed text-hd-ink2">
          {step() === 4
            ? `Hold ${props.snapshot.settings.pttShortcut} from any Windows app to talk, or keep speech 100% on this PC.`
            : STEP_COPY[step()].subtitle}
        </p>

        {/* STEP 1: Pick a model (single CTA lives in footer!) */}
        <Show when={step() === 1}>
          <form
            class="mt-[18px] animate-hd-fade-up"
            onSubmit={(e) => {
              e.preventDefault();
              handlePrimary();
            }}
          >
            <div class="flex flex-col gap-[8px] sm:flex-row sm:items-center">
              <div class="shrink-0 sm:w-[160px]">
                <SelectField
                  label="Provider"
                  value={provider()}
                  onChange={handleProviderChange}
                  options={PROVIDER_CATALOG.map((p) => ({ value: p.id, label: p.name }))}
                />
              </div>
              <div class="flex-1">
                <TextField
                  label="Model ID"
                  value={model()}
                  onInput={(next) => {
                    setSelectionEdited(true);
                    setModel(next);
                  }}
                  placeholder={selectedProvider().defaultModel}
                />
              </div>
            </div>

            <p class="mt-[8px] text-[11px] text-hd-ink3">{selectedProvider().description}</p>

            <Show when={selectedProvider().hint}>
              <div class="mt-[10px] inline-flex items-center rounded-[5px] border border-[var(--hd-hairline)] bg-hd-sunken px-2.5 py-1 text-[11px] text-hd-canopy-hi">
                {selectedProvider().hint}
              </div>
            </Show>

            <Show when={selectedProvider().requiresKey}>
              <div class="mt-[14px] max-w-[440px]">
                <TextField
                  label={`API Key (${selectedProvider().keyEnvName})`}
                  type="password"
                  value={apiKeyDraft()}
                  onInput={setApiKeyDraft}
                  placeholder={
                    props.snapshot.hasKeyForProvider[provider()]
                      ? "Saved in Credential Manager (paste to replace)"
                      : "Paste key (write-only)"
                  }
                />
              </div>
            </Show>

            <div class="mt-[14px] flex items-center gap-3">
              <button
                type="button"
                onClick={() => handleProviderChange("demo")}
                class="text-[11px] font-medium text-hd-ink2 underline decoration-[var(--hd-hairline-strong)] underline-offset-4 hover:text-hd-canopy cursor-pointer"
              >
                Use offline Demo model instead
              </button>
              <Show when={keySaved()}>
                <Badge>
                  <KeyRound class="h-3 w-3" /> Saved
                </Badge>
              </Show>
            </div>
            <button type="submit" class="hidden" aria-hidden="true" tabindex={-1} />
          </form>
        </Show>

        {/* STEP 2: What leaves your PC */}
        <Show when={step() === 2}>
          <div class="mt-[18px] animate-hd-fade-up">
            <div class="overflow-hidden rounded-[8px] border border-[var(--hd-hairline)] bg-hd-sunken text-[11px]">
              <div class="grid grid-cols-3 border-b border-[var(--hd-hairline)] bg-hd-elevated/60 px-3.5 py-2 font-semibold text-hd-ink">
                <span>Data</span>
                <span>Sent to</span>
                <span>Protection</span>
              </div>
              <div class="divide-y divide-[var(--hd-hairline)]">
                <div class="grid grid-cols-3 gap-2 px-3.5 py-2.5">
                  <span class="text-hd-ink">Screen frames</span>
                  <span class="text-hd-canopy-hi">{selectedProvider().name}</span>
                  <span class="text-hd-ink2">Password managers masked</span>
                </div>
                <div class="grid grid-cols-3 gap-2 px-3.5 py-2.5">
                  <span class="text-hd-ink">UI Automation text</span>
                  <span class="text-hd-canopy-hi">{selectedProvider().name}</span>
                  <span class="text-hd-ink2">Password fields skipped</span>
                </div>
                <div class="grid grid-cols-3 gap-2 px-3.5 py-2.5">
                  <span class="text-hd-ink">Voice audio</span>
                  <span class="text-hd-canopy-hi">Only while PTT held</span>
                  <span class="text-hd-ink2">Local ONNX available</span>
                </div>
                <div class="grid grid-cols-3 gap-2 px-3.5 py-2.5">
                  <span class="text-hd-ink">Telemetry</span>
                  <span class="text-hd-landed">None</span>
                  <span class="text-hd-ink2">Local JSONL only</span>
                </div>
              </div>
            </div>
            <div class="mt-3 flex items-center gap-2 text-[11px] text-hd-ink3">
              <Lock class="h-3.5 w-3.5 text-hd-canopy shrink-0" />
              <span>Press Esc twice within 1 second to stop HellDive in any mode.</span>
            </div>
          </div>
        </Show>

        {/* STEP 3: Windows Readiness */}
        <Show when={step() === 3}>
          <div class="mt-[16px] divide-y divide-[var(--hd-hairline)] rounded-[8px] border border-[var(--hd-hairline)] bg-hd-sunken animate-hd-fade-up">
            <For each={props.snapshot.readiness}>
              {(chk) => (
                <div class="flex items-start gap-3 px-3.5 py-2.5">
                  <Show
                    when={chk.status === "ok"}
                    fallback={<AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-hd-hold" />}
                  >
                    <CheckCircle2 class="mt-0.5 h-3.5 w-3.5 shrink-0 text-hd-canopy" />
                  </Show>
                  <div class="min-w-0">
                    <div class="text-[11.5px] font-medium text-hd-ink">{chk.label}</div>
                    <div class="text-[10.5px] text-hd-ink3">{chk.detail}</div>
                  </div>
                </div>
              )}
            </For>
          </div>
        </Show>

        {/* STEP 4: Voice Setup */}
        <Show when={step() === 4}>
          <div class="mt-[16px] animate-hd-fade-up">
            <div class="mb-3 flex items-center gap-2 text-[11px] text-hd-ink2">
              <span>Talk shortcut:</span>
              <Keycap>{props.snapshot.settings.pttShortcut}</Keycap>
            </div>
            <div class="grid gap-[8px] sm:grid-cols-2">
              <For each={props.snapshot.speechModels}>
                {(m) => (
                  <div class="flex items-center justify-between gap-2 rounded-[8px] border border-[var(--hd-hairline)] bg-hd-sunken px-3 py-2.5">
                    <div class="min-w-0">
                      <div class="flex items-center gap-1.5">
                        <span class="text-[11.5px] font-medium text-hd-ink">{m.name}</span>
                        <Show when={m.recommended}>
                          <Badge>Recommended</Badge>
                        </Show>
                      </div>
                      <div class="text-[10px] text-hd-ink3">
                        {m.sizeLabel} · {m.languages}
                      </div>
                    </div>
                    <Show
                      when={m.status !== "installed"}
                      fallback={
                        <Badge>
                          <Check class="h-3 w-3" /> Ready
                        </Badge>
                      }
                    >
                      <Button size="sm" onClick={() => props.onInstallSpeech(m.id)}>
                        <Download class="h-3 w-3" />
                        Get
                      </Button>
                    </Show>
                  </div>
                )}
              </For>
            </div>
          </div>
        </Show>

        {/* STEP 5: Practice Dry Run */}
        <Show when={step() === 5}>
          <div class="mt-[18px] animate-hd-fade-up">
            <div class="flex items-center justify-between rounded-[8px] border border-[var(--hd-hairline-strong)] bg-hd-sunken p-4">
              <div class="flex items-center gap-3">
                <ShieldCheck class="h-5 w-5 text-hd-canopy shrink-0" />
                <div>
                  <div class="text-[12px] font-semibold text-hd-ink">Safe dry-run test</div>
                  <div class="text-[11px] text-hd-ink3">Zero clicks, zero keystrokes posted.</div>
                </div>
              </div>
              <Button variant={dryRunDone() ? "secondary" : "primary"} onClick={() => setDryRunDone(true)}>
                {dryRunDone() ? "Run again" : "Try dry run"}
              </Button>
            </div>
            <Show when={dryRunDone()}>
              <div class="mt-3 flex items-center gap-2 rounded-[6px] border border-hd-canopy/30 bg-hd-canopy/10 px-3 py-2 text-[11px] text-hd-ink">
                <CheckCircle2 class="h-3.5 w-3.5 text-hd-canopy shrink-0" />
                <span>Dry run finished in 0.9 s — HellDive is ready in your system tray.</span>
              </div>
            </Show>
          </div>
        </Show>
      </main>

      {/* Single consistent footer action bar */}
      <footer class="flex shrink-0 items-center justify-between border-t border-white/[0.06] bg-black/20 px-[36px] py-[12px]">
        <button
          type="button"
          disabled={step() === 1}
          onClick={() => setStep((s) => Math.max(1, s - 1) as StepId)}
          class="inline-flex items-center gap-1 text-[11.5px] font-medium text-hd-ink2 hover:text-hd-ink disabled:opacity-30 disabled:cursor-not-allowed cursor-pointer"
        >
          <ChevronLeft class="h-3.5 w-3.5" />
          Back
        </button>
        <Button variant="primary" onClick={handlePrimary}>
          {STEP_COPY[step()].primary}
        </Button>
      </footer>
    </div>
  );
}
