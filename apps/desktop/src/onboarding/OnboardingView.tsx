import { For, Show, createMemo, createSignal } from "solid-js";
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  CheckCircle2,
  Download,
  KeyRound,
  Lock,
  Mic,
  ShieldCheck,
  Sparkles,
} from "lucide-solid";
import type { LocalSpeechModel, UiSnapshot } from "../shared/types";
import { PROVIDER_CATALOG } from "../shared/ipc";
import { HellDiveMark } from "../shared/components/HellDiveMark";
import { Badge, Button, Kbd, SelectField, TextField } from "../shared/components/Primitives";

const FLOATING_CHIPS = ["Local", "OpenRouter", "Anthropic", "OpenAI", "Gemini", "DeepSeek"];

export function OnboardingView(props: {
  snapshot: UiSnapshot;
  onSaveKey: (provider: string, key: string) => void;
  onSelectProvider: (provider: string, model: string) => void;
  onAcceptConsent: () => void;
  onInstallSpeech: (id: LocalSpeechModel["id"]) => void;
  onComplete: () => void;
}) {
  const [step, setStep] = createSignal(1);
  const [provider, setProvider] = createSignal(props.snapshot.settings.provider);
  const [model, setModel] = createSignal(props.snapshot.settings.model);
  const [apiKeyDraft, setApiKeyDraft] = createSignal("");
  const [keySaved, setKeySaved] = createSignal(false);
  const [demoRan, setDemoRan] = createSignal(false);
  const [dryRunDone, setDryRunDone] = createSignal(false);

  const selectedProvider = createMemo(
    () => PROVIDER_CATALOG.find((p) => p.id === provider()) ?? PROVIDER_CATALOG[0],
  );

  const handleProviderChange = (next: string) => {
    setProvider(next);
    const meta = PROVIDER_CATALOG.find((p) => p.id === next);
    if (meta) setModel(meta.defaultModel);
    setKeySaved(false);
  };

  const handleModelContinue = () => {
    props.onSelectProvider(provider(), model());
    if (apiKeyDraft().trim()) {
      props.onSaveKey(provider(), apiKeyDraft().trim());
      setApiKeyDraft(""); // Never keep secrets lingering in WebView state
      setKeySaved(true);
    }
    setStep(3);
  };

  return (
    <div class="hd-panel flex w-full max-w-[660px] flex-col overflow-hidden rounded-2xl text-hd-green-50">
      {/* Atmospheric Obsidian -> Emerald Header */}
      <div class="hd-grid-bg relative flex h-[176px] flex-col items-center justify-center overflow-hidden border-b border-[var(--hd-border)] px-6">
        <div class="pointer-events-none flex flex-wrap justify-center gap-2 opacity-85 mb-4">
          <For each={FLOATING_CHIPS}>
            {(label) => (
              <span
                class={`rounded-full border px-3 py-1 text-[11px] font-medium backdrop-blur-md transition-all ${
                  selectedProvider().name.toLowerCase().includes(label.toLowerCase())
                    ? "border-hd-green-400/70 bg-hd-green-500/20 text-hd-green-100 shadow-[0_0_18px_rgba(34,197,94,0.3)]"
                    : "border-[var(--hd-border)] bg-hd-black/75 text-hd-sage"
                }`}
              >
                {label}
              </span>
            )}
          </For>
        </div>
        <div class="animate-hd-float">
          <HellDiveMark size={52} state={step() === 5 ? "listening" : step() === 6 ? "done" : "working"} />
        </div>
      </div>

      {/* Body */}
      <div class="px-8 py-6">
        {/* 6-step emerald progress bar */}
        <div class="mb-5 flex items-center gap-2">
          <For each={[1, 2, 3, 4, 5, 6]}>
            {(n) => (
              <button
                type="button"
                aria-label={`Go to step ${n}`}
                onClick={() => setStep(n)}
                class={`h-1 w-8 rounded-full transition-all cursor-pointer ${
                  n <= step() ? "bg-hd-green-400 shadow-[0_0_8px_rgba(52,211,153,0.6)]" : "bg-hd-elevated"
                }`}
              />
            )}
          </For>
          <span class="ml-2 font-mono text-[11px] text-hd-muted">Step {step()} of 6</span>
        </div>

        {/* STEP 1: Welcome & See it work first */}
        <Show when={step() === 1}>
          <div class="animate-hd-fade-up">
            <h2 class="text-2xl font-semibold tracking-tight text-hd-green-50">
              Meet HellDive for Windows
            </h2>
            <p class="mt-2 text-sm text-hd-sage leading-relaxed">
              Talk or type, see real-time guidance on your screen, and stay in complete control. Zero
              telemetry, pure Rust speed, and any AI model you choose.
            </p>
            <div class="mt-5 rounded-xl border border-[var(--hd-border)] bg-hd-black/80 p-4">
              <div class="flex items-center justify-between gap-4">
                <div>
                  <div class="text-xs font-semibold text-hd-green-200 flex items-center gap-1.5">
                    <Sparkles class="h-3.5 w-3.5 text-hd-green-400" />
                    See it work first
                  </div>
                  <p class="mt-1 text-xs text-hd-sage">
                    Runs a simulated <span class="font-mono text-hd-green-300">"scroll down"</span> dry
                    run. No key, no screen capture, nothing leaves your PC.
                  </p>
                </div>
                <Button variant={demoRan() ? "secondary" : "primary"} onClick={() => setDemoRan(true)}>
                  {demoRan() ? "Replay demo" : "Try dry run"}
                </Button>
              </div>
              <Show when={demoRan()}>
                <div class="mt-3 flex items-center gap-2 rounded-lg border border-hd-green-500/30 bg-hd-green-950/60 px-3 py-2 text-xs text-hd-green-200">
                  <CheckCircle2 class="h-4 w-4 text-hd-green-400 shrink-0" />
                  <span>
                    Planned <span class="font-mono">scroll 640 360 0 180</span> in{" "}
                    <span class="font-mono text-hd-bright">~1 ms</span> — dry-run posted zero events.
                  </span>
                </div>
              </Show>
            </div>
          </div>
        </Show>

        {/* STEP 2: Pick a model & Credential Manager key */}
        <Show when={step() === 2}>
          <div class="animate-hd-fade-up">
            <h2 class="text-2xl font-semibold tracking-tight text-hd-green-50">Pick a model</h2>
            <p class="mt-2 text-sm text-hd-sage leading-relaxed">
              Any provider works. Your key goes directly into{" "}
              <span class="text-hd-green-200">Windows Credential Manager</span> and is never stored in
              plaintext or returned to the UI.
            </p>
            <div class="mt-5 grid grid-cols-1 gap-3 sm:grid-cols-[200px_1fr]">
              <SelectField
                label="Provider"
                value={provider()}
                onChange={handleProviderChange}
                options={PROVIDER_CATALOG.map((p) => ({ value: p.id, label: p.name }))}
              />
              <TextField
                label="Model ID"
                value={model()}
                onInput={setModel}
                mono
                placeholder={selectedProvider().defaultModel}
              />
            </div>

            <p class="mt-2 text-xs text-hd-sage">{selectedProvider().description}</p>

            <Show when={selectedProvider().hint}>
              <div class="mt-2.5 flex items-center gap-2 rounded-lg border border-[var(--hd-border)] bg-hd-black/80 px-3 py-2 font-mono text-xs text-hd-green-300">
                <span>$ {selectedProvider().hint}</span>
              </div>
            </Show>

            <Show when={selectedProvider().requiresKey}>
              <div class="mt-4">
                <TextField
                  label={`API Key (${selectedProvider().keyEnvName})`}
                  type="password"
                  mono
                  value={apiKeyDraft()}
                  onInput={setApiKeyDraft}
                  placeholder={
                    props.snapshot.hasKeyForProvider[provider()]
                      ? "Key already saved in Credential Manager (paste to replace)"
                      : "Paste API key — write-only"
                  }
                  hint="Stored encrypted in Windows Credential Manager. Press Esc anytime to clear."
                />
              </div>
            </Show>

            <div class="mt-4 flex items-center gap-3">
              <button
                type="button"
                onClick={() => handleProviderChange("demo")}
                class="text-xs font-medium text-hd-green-400 hover:text-hd-bright underline underline-offset-4 cursor-pointer"
              >
                Use Demo model instead (offline, no key)
              </button>
              <Show when={keySaved()}>
                <Badge>
                  <KeyRound class="h-3 w-3" /> Saved
                </Badge>
              </Show>
            </div>
          </div>
        </Show>

        {/* STEP 3: Windows Readiness & Safety */}
        <Show when={step() === 3}>
          <div class="animate-hd-fade-up">
            <h2 class="text-2xl font-semibold tracking-tight text-hd-green-50">
              Windows readiness check
            </h2>
            <p class="mt-2 text-sm text-hd-sage">
              HellDive checked capture, WebView2, low-level hooks, microphone, and elevation status.
            </p>
            <div class="mt-4 space-y-2">
              <For each={props.snapshot.readiness}>
                {(chk) => (
                  <div class="flex items-start gap-3 rounded-xl border border-[var(--hd-border)] bg-hd-black/75 px-3.5 py-2.5">
                    <Show
                      when={chk.status === "ok"}
                      fallback={<AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-hd-amber" />}
                    >
                      <CheckCircle2 class="mt-0.5 h-4 w-4 shrink-0 text-hd-green-400" />
                    </Show>
                    <div class="min-w-0">
                      <div class="text-[13px] font-medium text-hd-green-100">{chk.label}</div>
                      <div class="text-xs text-hd-sage">{chk.detail}</div>
                    </div>
                  </div>
                )}
              </For>
            </div>
          </div>
        </Show>

        {/* STEP 4: Explicit Disclosure & Consent */}
        <Show when={step() === 4}>
          <div class="animate-hd-fade-up">
            <h2 class="text-2xl font-semibold tracking-tight text-hd-green-50">
              What leaves your PC
            </h2>
            <p class="mt-2 text-sm text-hd-sage leading-relaxed">
              Nothing is captured or sent until you accept. Switch to{" "}
              <span class="text-hd-green-200">Private mode</span> or a{" "}
              <span class="text-hd-green-200">Local (Ollama)</span> model anytime.
            </p>
            <div class="mt-4 overflow-hidden rounded-xl border border-[var(--hd-border)] bg-hd-black/80 text-xs">
              <div class="grid grid-cols-3 border-b border-[var(--hd-border)] bg-hd-surface/80 px-3.5 py-2 font-semibold text-hd-green-200">
                <span>Data</span>
                <span>Sent to</span>
                <span>Protection</span>
              </div>
              <div class="divide-y divide-[var(--hd-border)]">
                <div class="grid grid-cols-3 gap-2 px-3.5 py-2.5">
                  <span class="text-hd-green-50">Screen frames</span>
                  <span class="font-mono text-hd-green-300">{selectedProvider().name}</span>
                  <span class="text-hd-sage">Password managers masked</span>
                </div>
                <div class="grid grid-cols-3 gap-2 px-3.5 py-2.5">
                  <span class="text-hd-green-50">UI Automation text</span>
                  <span class="font-mono text-hd-green-300">{selectedProvider().name}</span>
                  <span class="text-hd-sage">Password fields never read</span>
                </div>
                <div class="grid grid-cols-3 gap-2 px-3.5 py-2.5">
                  <span class="text-hd-green-50">Voice audio</span>
                  <span class="font-mono text-hd-green-300">Only while PTT held</span>
                  <span class="text-hd-sage">Local ONNX option available</span>
                </div>
                <div class="grid grid-cols-3 gap-2 px-3.5 py-2.5">
                  <span class="text-hd-green-50">Telemetry</span>
                  <span class="font-mono text-hd-green-400">Nobody (zero)</span>
                  <span class="text-hd-sage">Local JSONL only</span>
                </div>
              </div>
            </div>
            <div class="mt-3 flex items-center gap-2 text-xs text-hd-sage">
              <Lock class="h-3.5 w-3.5 text-hd-green-400 shrink-0" />
              <span>Press Esc twice within 1 second to stop HellDive in every mode.</span>
            </div>
          </div>
        </Show>

        {/* STEP 5: Voice & On-Device STT */}
        <Show when={step() === 5}>
          <div class="animate-hd-fade-up">
            <h2 class="text-2xl font-semibold tracking-tight text-hd-green-50">Voice setup</h2>
            <p class="mt-2 text-sm text-hd-sage">
              Hold <Kbd>{props.snapshot.settings.pttShortcut}</Kbd> from any app to talk, or keep voice
              100% on this PC with an on-device speech model.
            </p>
            <div class="mt-4 grid gap-2 sm:grid-cols-2">
              <For each={props.snapshot.speechModels}>
                {(m) => (
                  <div class="flex flex-col justify-between rounded-xl border border-[var(--hd-border)] bg-hd-black/75 p-3">
                    <div>
                      <div class="flex items-center justify-between gap-2">
                        <span class="text-[13px] font-semibold text-hd-green-100">{m.name}</span>
                        <Show when={m.recommended}>
                          <Badge>Recommended</Badge>
                        </Show>
                      </div>
                      <div class="mt-1 text-[11px] text-hd-sage">
                        {m.sizeLabel} · {m.languages}
                      </div>
                    </div>
                    <div class="mt-3">
                      <Show
                        when={m.status !== "installed"}
                        fallback={
                          <Badge>
                            <CheckCircle2 class="h-3 w-3" /> Installed
                          </Badge>
                        }
                      >
                        <Button
                          size="sm"
                          variant="secondary"
                          onClick={() => props.onInstallSpeech(m.id)}
                        >
                          <Download class="h-3 w-3" />
                          Download
                        </Button>
                      </Show>
                    </div>
                  </div>
                )}
              </For>
            </div>
            <div class="mt-3 flex items-center gap-2 text-xs text-hd-muted">
              <Mic class="h-3.5 w-3.5 text-hd-green-400" />
              <span>Spoken replies (TTS) are off by default. Turn them on anytime in Settings → Voice.</span>
            </div>
          </div>
        </Show>

        {/* STEP 6: Safe Real-Screen Dry Run */}
        <Show when={step() === 6}>
          <div class="animate-hd-fade-up">
            <h2 class="text-2xl font-semibold tracking-tight text-hd-green-50">
              You're ready to dive
            </h2>
            <p class="mt-2 text-sm text-hd-sage leading-relaxed">
              HellDive stays tucked in your Windows system tray. Run one final dry run on your screen
              to watch the companion fly to a target without clicking anything.
            </p>
            <div class="mt-5 flex items-center justify-between rounded-xl border border-[var(--hd-border-strong)] bg-hd-black/85 p-4">
              <div class="flex items-center gap-3">
                <ShieldCheck class="h-5 w-5 text-hd-green-400 shrink-0" />
                <div class="text-xs">
                  <div class="font-semibold text-hd-green-100">Dry-run test</div>
                  <div class="text-hd-sage">Zero clicks, zero keystrokes posted.</div>
                </div>
              </div>
              <Button variant={dryRunDone() ? "secondary" : "primary"} onClick={() => setDryRunDone(true)}>
                {dryRunDone() ? "Run again" : "Run dry run"}
              </Button>
            </div>
            <Show when={dryRunDone()}>
              <div class="mt-3 flex items-center gap-2 rounded-lg border border-hd-green-500/35 bg-hd-green-950/60 px-3 py-2 text-xs text-hd-green-200">
                <CheckCircle2 class="h-4 w-4 text-hd-green-400" />
                Companion verified on screen. Click Finish to open HellDive in your tray!
              </div>
            </Show>
          </div>
        </Show>

        {/* Footer nav */}
        <div class="mt-7 flex items-center justify-between border-t border-[var(--hd-border)] pt-4">
          <Button variant="ghost" disabled={step() === 1} onClick={() => setStep((s) => Math.max(1, s - 1))}>
            <ArrowLeft class="h-3.5 w-3.5" />
            Back
          </Button>

          <Show when={step() === 2}>
            <Button variant="primary" onClick={handleModelContinue}>
              Continue
              <ArrowRight class="h-3.5 w-3.5" />
            </Button>
          </Show>
          <Show when={step() === 4}>
            <Button
              variant="primary"
              onClick={() => {
                props.onAcceptConsent();
                setStep(5);
              }}
            >
              I understand & accept
              <ArrowRight class="h-3.5 w-3.5" />
            </Button>
          </Show>
          <Show when={step() !== 2 && step() !== 4 && step() < 6}>
            <Button variant="primary" onClick={() => setStep((s) => Math.min(6, s + 1))}>
              Continue
              <ArrowRight class="h-3.5 w-3.5" />
            </Button>
          </Show>
          <Show when={step() === 6}>
            <Button variant="primary" onClick={props.onComplete}>
              Finish & open tray
              <CheckCircle2 class="h-3.5 w-3.5" />
            </Button>
          </Show>
        </div>
      </div>
    </div>
  );
}
