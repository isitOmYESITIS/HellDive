import { For, Show, createEffect, createSignal, onCleanup } from "solid-js";
import {
  Check,
  Copy,
  Cpu,
  Download,
  Info,
  Keyboard,
  Lock,
  Mic,
  Plus,
  RotateCcw,
  Settings,
  Shield,
  Trash2,
  X,
} from "lucide-solid";
import type { AgentMode, AppSettings, LocalSpeechModel, UiSnapshot } from "../shared/types";
import { PROVIDER_CATALOG, checkForUpdates, installUpdate } from "../shared/ipc";
import { HellDiveMark } from "../shared/components/HellDiveMark";
import {
  Badge,
  Button,
  Keycap,
  ModeSegments,
  SecondaryButton,
  SegmentedControl,
  SelectField,
  ShortcutRecorder,
  Stepper,
  TextField,
  Toggle,
} from "../shared/components/Primitives";

type Pane = "general" | "voice" | "models" | "safety" | "shortcuts" | "privacy" | "about";

const KEY_ACCOUNTS: Array<{ env: string; provider: string }> = [
  { env: "OPENROUTER_API_KEY", provider: "openrouter" },
  { env: "OPENAI_API_KEY", provider: "openai" },
  { env: "ANTHROPIC_API_KEY", provider: "anthropic" },
  { env: "GEMINI_API_KEY", provider: "gemini" },
  { env: "DEEPSEEK_API_KEY", provider: "deepseek" },
  { env: "AI_GATEWAY_API_KEY", provider: "vercel" },
];

const PANES: Array<{ id: Pane; label: string; subtitle: string; icon: typeof Settings }> = [
  {
    id: "general",
    label: "General",
    subtitle: "Mode defaults, floating logo dot, overlay drawing, and startup.",
    icon: Settings,
  },
  {
    id: "voice",
    label: "Voice",
    subtitle: "Push-to-talk speech recognition, on-device models, and spoken replies.",
    icon: Mic,
  },
  {
    id: "models",
    label: "Models",
    subtitle: "Model providers, local servers, and Windows Credential Manager keys.",
    icon: Cpu,
  },
  {
    id: "safety",
    label: "Safety",
    subtitle: "Confirmations, Drive mode guardrails, and pointer takeover.",
    icon: Shield,
  },
  {
    id: "shortcuts",
    label: "Shortcuts",
    subtitle: "Global keyboard bindings and MCP setup snippets.",
    icon: Keyboard,
  },
  {
    id: "privacy",
    label: "Privacy",
    subtitle: "Capture scope, password manager masking, and excluded apps.",
    icon: Lock,
  },
  {
    id: "about",
    label: "About",
    subtitle: "Version details, signed updates, and sanitized diagnostics.",
    icon: Info,
  },
];

const MCP_SNIPPETS = [
  { id: "claude", name: "Claude Code", cmd: "claude mcp add helldive -- helldive mcp" },
  {
    id: "cursor",
    name: "Cursor",
    cmd: '{ "mcpServers": { "helldive": { "command": "helldive", "args": ["mcp"] } } }',
  },
] as const;

export function SettingsView(props: {
  snapshot: UiSnapshot;
  fullWindow?: boolean;
  onUpdate: (patch: Partial<AppSettings>) => void;
  onModeChange: (mode: AgentMode) => void;
  onSaveKey: (provider: string, key: string) => void;
  onDeleteKey?: (provider: string) => void;
  onInstallSpeech: (id: LocalSpeechModel["id"]) => void;
  onRemoveSpeech: (id: LocalSpeechModel["id"]) => void;
  onCopyReport: () => void;
  onRunOnboarding?: () => void;
}) {
  const [pane, setPane] = createSignal<Pane>("general");
  const [keyAccount, setKeyAccount] = createSignal("OPENROUTER_API_KEY");
  const [keyDraft, setKeyDraft] = createSignal("");
  const [excludedInput, setExcludedInput] = createSignal("");
  const [copiedId, setCopiedId] = createSignal<string | null>(null);
  const [updateStatus, setUpdateStatus] = createSignal<string | null>(null);
  const [updateAvailable, setUpdateAvailable] = createSignal(false);
  const [checkingUpdate, setCheckingUpdate] = createSignal(false);

  const s = () => props.snapshot.settings;

  // Draft values for text/URL fields so backend strict validation runs on commit
  // (blur/Enter), never mid-keystroke while typing partial URLs.
  const [modelDraft, setModelDraft] = createSignal(s().model);
  const [deciderDraft, setDeciderDraft] = createSignal(s().decider);
  const [ollamaUrlDraft, setOllamaUrlDraft] = createSignal(s().ollamaUrl);
  const [lmstudioUrlDraft, setLmstudioUrlDraft] = createSignal(s().lmstudioUrl);
  const [vllmUrlDraft, setVllmUrlDraft] = createSignal(s().vllmUrl);
  const [sttLangDraft, setSttLangDraft] = createSignal(s().sttLanguage);

  createEffect(() => setModelDraft(s().model));
  createEffect(() => setDeciderDraft(s().decider));
  createEffect(() => setOllamaUrlDraft(s().ollamaUrl));
  createEffect(() => setLmstudioUrlDraft(s().lmstudioUrl));
  createEffect(() => setVllmUrlDraft(s().vllmUrl));
  createEffect(() => setSttLangDraft(s().sttLanguage));

  let copyTimer: ReturnType<typeof setTimeout> | undefined;
  let scrollRef: HTMLDivElement | undefined;
  onCleanup(() => {
    if (copyTimer) clearTimeout(copyTimer);
  });

  const selectPane = (next: Pane) => {
    setPane(next);
    if (scrollRef) scrollRef.scrollTop = 0;
  };

  const commitField = <K extends keyof AppSettings>(key: K, raw: string) => {
    const trimmed = raw.trim();
    if (trimmed !== s()[key]) {
      props.onUpdate({ [key]: trimmed } as Partial<AppSettings>);
    }
  };

  const handleProviderChange = (provider: string) => {
    const meta = PROVIDER_CATALOG.find((p) => p.id === provider);
    if (meta) {
      setModelDraft(meta.defaultModel);
      props.onUpdate({ provider, model: meta.defaultModel });
    } else {
      props.onUpdate({ provider });
    }
  };

  const handleSaveKeySubmit = (e?: Event) => {
    e?.preventDefault();
    const trimmed = keyDraft().trim();
    if (!trimmed) return;
    props.onSaveKey(selectedKeyProvider(), trimmed);
    setKeyDraft("");
  };

  const handleAddExcluded = (e?: Event) => {
    e?.preventDefault();
    const exe = excludedInput().trim();
    if (!exe) return;
    const exists = s().excludedApps.some((a) => a.toLowerCase() === exe.toLowerCase());
    if (exists) {
      setExcludedInput("");
      return;
    }
    props.onUpdate({ excludedApps: [...s().excludedApps, exe] });
    setExcludedInput("");
  };

  const handleCheckUpdates = async () => {
    setCheckingUpdate(true);
    setUpdateStatus("Checking signed release feed...");
    try {
      const res = await checkForUpdates();
      setUpdateAvailable(Boolean(res.available && res.version));
      setUpdateStatus(
        res.available && res.version
          ? `Signed update ${res.version} available (current: ${res.currentVersion}).`
          : `Up to date (${res.currentVersion}).`,
      );
    } catch (err) {
      setUpdateAvailable(false);
      setUpdateStatus(err instanceof Error ? err.message : String(err));
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleInstallUpdate = async () => {
    setCheckingUpdate(true);
    setUpdateStatus("Downloading and verifying signed update...");
    try {
      const installed = await installUpdate();
      setUpdateAvailable(false);
      setUpdateStatus(
        installed
          ? "Signed update verified and installed. Restart HellDive to apply."
          : "No update available.",
      );
    } catch (err) {
      setUpdateStatus(err instanceof Error ? err.message : String(err));
    } finally {
      setCheckingUpdate(false);
    }
  };

  const selectedKeyProvider = () =>
    KEY_ACCOUNTS.find((a) => a.env === keyAccount())?.provider ?? "openrouter";
  const selectedKeyPresent = () =>
    Boolean(props.snapshot.hasKeyForProvider[selectedKeyProvider()]);

  const activePane = () => PANES.find((p) => p.id === pane()) ?? PANES[0];

  const copySnippet = (id: string, text: string) => {
    navigator.clipboard?.writeText(text).catch(() => {});
    setCopiedId(id);
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => {
      copyTimer = undefined;
      setCopiedId(null);
    }, 1500);
  };

  return (
    <div
      class={
        props.fullWindow
          ? "hd-popover-shell flex h-full w-full overflow-hidden text-hd-ink shadow-none"
          : "hd-popover-shell flex h-[560px] w-full max-w-[780px] overflow-hidden rounded-[20px] text-hd-ink"
      }
    >
      {/* Left obsidian navigation rail */}
      <aside class="flex w-[184px] shrink-0 flex-col border-r border-white/[0.06] bg-black/20 p-3">
        <div class="mb-3 flex items-center gap-2.5 px-2 pt-1">
          <HellDiveMark size={22} state="idle" />
          <div class="min-w-0 leading-tight">
            <div class="text-[13px] font-semibold tracking-[-0.02em] text-hd-ink">HellDive</div>
            <div class="text-[10px] text-hd-ink3">Settings</div>
          </div>
        </div>

        <nav aria-label="Settings panes" class="space-y-1">
          <For each={PANES}>
            {(item) => {
              const Icon = item.icon;
              const active = () => pane() === item.id;
              return (
                <button
                  type="button"
                  aria-current={active() ? "page" : undefined}
                  onClick={() => selectPane(item.id)}
                  class={`flex h-[32px] w-full items-center gap-2.5 rounded-[10px] px-2.5 text-[12px] transition-all cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-hd-canopy/70 ${
                    active()
                      ? "bg-white/[0.1] font-semibold text-hd-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.09)]"
                      : "font-medium text-hd-ink2 hover:bg-white/[0.05] hover:text-hd-ink"
                  }`}
                >
                  <Icon
                    class={`h-[14px] w-[14px] shrink-0 ${
                      active() ? "text-hd-canopy-hi" : "text-hd-ink3"
                    }`}
                  />
                  <span class="truncate">{item.label}</span>
                </button>
              );
            }}
          </For>
        </nav>

        <div class="mt-auto rounded-[12px] bg-white/[0.035] px-3 py-2.5 text-[10px] leading-relaxed text-hd-ink3">
          <div class="font-medium text-hd-ink2">Local-first</div>
          <div>Zero telemetry.</div>
          <div>Keys in Credential Manager.</div>
        </div>
      </aside>

      {/* Main settings pane (single scroll container, zero double scrollbars) */}
      <main class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
        <header class="shrink-0 px-6 pt-5 pb-3">
          <h2 class="text-[17px] font-semibold tracking-[-0.02em] text-hd-ink">
            {activePane().label}
          </h2>
          <p class="mt-0.5 text-[11px] text-hd-ink3">{activePane().subtitle}</p>
        </header>

        <div
          ref={(el) => {
            scrollRef = el;
          }}
          class="min-h-0 flex-1 overflow-y-auto overflow-x-hidden px-6 pb-5 space-y-3"
        >
          {/* GENERAL */}
          <Show when={pane() === "general"}>
            <Card title="Behaviour">
              <Row label="Input mode">
                <div class="w-[308px]">
                  <ModeSegments
                    mode={props.snapshot.mode}
                    driveAllowed={s().driveAllowed}
                    onChange={props.onModeChange}
                  />
                </div>
              </Row>
              <div class="py-2">
                <div class="flex items-center justify-between gap-3">
                  <div>
                    <div class="text-[12px] font-medium text-hd-ink">Speed</div>
                    <div class="text-[10.5px] text-hd-ink3">
                      Careful waits for the screen to settle after each step.
                    </div>
                  </div>
                  <div class="flex shrink-0 items-center gap-2">
                    <span class="text-[10px] text-hd-ink3">Careful</span>
                    <input
                      type="range"
                      min="0"
                      max="1"
                      step="0.5"
                      value={s().speed}
                      aria-label="Speed"
                      onInput={(e) => props.onUpdate({ speed: Number(e.currentTarget.value) })}
                      class="w-[110px] accent-[#22c55e] cursor-pointer"
                    />
                    <span class="text-[10px] text-hd-ink3">Fast</span>
                  </div>
                </div>
              </div>
              <div class="flex items-center justify-between gap-4 py-2">
                <div class="min-w-0">
                  <div class="flex items-center gap-2">
                    <span class="text-[12px] font-medium text-hd-ink">Show floating dot</span>
                    <Show when={s().showFloatingDot}>
                      <button
                        type="button"
                        onClick={() => props.onUpdate({ dotX: 0.96, dotY: 0.78 })}
                        class="inline-flex h-[20px] items-center gap-1 rounded-full bg-white/[0.06] px-2 text-[10px] font-medium text-hd-ink2 hover:bg-white/[0.11] hover:text-hd-ink transition-colors cursor-pointer"
                      >
                        <RotateCcw class="h-[9.5px] w-[9.5px]" />
                        Reset position
                      </button>
                    </Show>
                  </div>
                  <div class="text-[10.5px] text-hd-ink3">
                    Drag anywhere on screen; clicks expand with the 22-slice Genie animation.
                  </div>
                </div>
                <Toggle
                  small
                  ariaLabel="Show floating dot"
                  checked={s().showFloatingDot}
                  onChange={(showFloatingDot) => props.onUpdate({ showFloatingDot })}
                />
              </div>
              <div class="grid grid-cols-2 gap-4 py-2">
                <CompactToggle
                  label="Companion mark"
                  checked={s().showBuddy}
                  onChange={(showBuddy) => props.onUpdate({ showBuddy })}
                />
                <CompactToggle
                  label="Follow cursor when idle"
                  checked={s().followCursor}
                  onChange={(followCursor) => props.onUpdate({ followCursor })}
                />
              </div>
            </Card>

            <Card title="Drawing on screen">
              <div class="grid grid-cols-2 gap-4 py-2">
                <CompactToggle
                  label="Draw on screen"
                  hint="Esc clears ink."
                  checked={s().drawingOn}
                  onChange={(drawingOn) => props.onUpdate({ drawingOn })}
                />
                <CompactToggle
                  label="Model sees drawings"
                  hint="Off keeps overlay hidden."
                  checked={s().drawVisible}
                  onChange={(drawVisible) => props.onUpdate({ drawVisible })}
                />
              </div>
              <Row label="Pointer speed">
                <div class="w-[196px]">
                  <SegmentedControl
                    compact
                    ariaLabel="Pointer speed"
                    value={s().cursorSpeed}
                    onChange={(cursorSpeed) => props.onUpdate({ cursorSpeed })}
                    options={[
                      { value: "slow", label: "Slow" },
                      { value: "normal", label: "Normal" },
                      { value: "fast", label: "Fast" },
                    ]}
                  />
                </div>
              </Row>
            </Card>

            <Card title="Startup & setup">
              <div class="grid grid-cols-2 gap-4 py-2">
                <CompactToggle
                  label="Launch on startup"
                  checked={s().autostart}
                  onChange={(autostart) => props.onUpdate({ autostart })}
                />
                <CompactToggle
                  label="Auto-start brain"
                  checked={s().autoStartBrain}
                  onChange={(autoStartBrain) => props.onUpdate({ autoStartBrain })}
                />
              </div>
              <Row label="First-run wizard">
                <SecondaryButton
                  class="rounded-full bg-white/[0.06] border-transparent hover:bg-white/[0.11]"
                  onClick={props.onRunOnboarding}
                >
                  Run again
                </SecondaryButton>
              </Row>
            </Card>
          </Show>

          {/* VOICE */}
          <Show when={pane() === "voice"}>
            <Card title="Speech-to-text">
              <div class="space-y-2.5 py-2.5">
                <div class="grid grid-cols-2 gap-3">
                  <SelectField
                    label="STT mode"
                    value={s().sttMode}
                    onChange={(sttMode) => props.onUpdate({ sttMode })}
                    options={[
                      { value: "cloud", label: "Cloud STT" },
                      { value: "on-device", label: "On-device ONNX" },
                      { value: "whisper-local", label: "whisper.cpp loopback" },
                      { value: "off", label: "Off" },
                    ]}
                  />
                  <CommitField
                    label="Language (ISO 639-1)"
                    value={sttLangDraft()}
                    placeholder="auto"
                    onInput={setSttLangDraft}
                    onCommit={() => commitField("sttLanguage", sttLangDraft())}
                  />
                </div>
                <div class="flex items-center justify-between gap-3 pt-0.5">
                  <span class="text-[11.5px] font-medium text-hd-ink2">Early transcription</span>
                  <div class="w-[230px]">
                    <SegmentedControl
                      compact
                      ariaLabel="Early transcription"
                      value={s().sttEarly}
                      onChange={(sttEarly) => props.onUpdate({ sttEarly })}
                      options={[
                        { value: "auto", label: "Auto (local)" },
                        { value: "on", label: "On" },
                        { value: "off", label: "Off" },
                      ]}
                    />
                  </div>
                </div>
              </div>
            </Card>

            <Card title="On-device speech models">
              <div class="grid grid-cols-2 gap-2 py-2.5">
                <For each={props.snapshot.speechModels}>
                  {(m) => (
                    <div class="flex items-center justify-between gap-2 rounded-[10px] bg-white/[0.04] px-3 py-2">
                      <div class="min-w-0">
                        <div class="flex items-center gap-1.5">
                          <span class="truncate text-[11.5px] font-medium text-hd-ink">
                            {m.name}
                          </span>
                          <Show when={m.recommended}>
                            <Badge>Best</Badge>
                          </Show>
                        </div>
                        <div class="truncate text-[10px] text-hd-ink3">
                          {m.sizeLabel} · {m.languages}
                        </div>
                      </div>
                      <Show
                        when={m.status === "installed"}
                        fallback={
                          <SecondaryButton
                            class="shrink-0 rounded-full bg-white/[0.07] border-transparent hover:bg-white/[0.12] px-2.5"
                            onClick={() => props.onInstallSpeech(m.id)}
                          >
                            <Download class="h-3 w-3" /> Get
                          </SecondaryButton>
                        }
                      >
                        <div class="flex shrink-0 items-center gap-1.5">
                          <Badge>Ready</Badge>
                          <button
                            type="button"
                            aria-label="Remove model"
                            onClick={() => props.onRemoveSpeech(m.id)}
                            class="text-hd-ink3 hover:text-hd-cutaway cursor-pointer"
                          >
                            <Trash2 class="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </Show>
                    </div>
                  )}
                </For>
              </div>
            </Card>

            <Card title="Spoken replies">
              <Toggle
                small
                checked={s().speakReplies}
                onChange={(speakReplies) => props.onUpdate({ speakReplies })}
                label="Speak replies out loud"
                description="Press talk shortcut or Esc to interrupt playback immediately."
              />
            </Card>
          </Show>

          {/* MODELS */}
          <Show when={pane() === "models"}>
            <Card title="Brain">
              <div class="space-y-2.5 py-2.5">
                <div class="grid grid-cols-[164px_1fr] gap-2.5">
                  <SelectField
                    label="Provider"
                    value={s().provider}
                    onChange={handleProviderChange}
                    options={PROVIDER_CATALOG.map((p) => ({ value: p.id, label: p.name }))}
                  />
                  <CommitField
                    label="Model ID"
                    value={modelDraft()}
                    onInput={setModelDraft}
                    onCommit={() => commitField("model", modelDraft())}
                  />
                </div>
                <div class="grid grid-cols-2 gap-2.5">
                  <CommitField
                    label="Fast decider"
                    value={deciderDraft()}
                    onInput={setDeciderDraft}
                    onCommit={() => commitField("decider", deciderDraft())}
                  />
                  <CommitField
                    label="Ollama URL"
                    value={ollamaUrlDraft()}
                    onInput={setOllamaUrlDraft}
                    onCommit={() => commitField("ollamaUrl", ollamaUrlDraft())}
                  />
                  <CommitField
                    label="LM Studio URL"
                    value={lmstudioUrlDraft()}
                    onInput={setLmstudioUrlDraft}
                    onCommit={() => commitField("lmstudioUrl", lmstudioUrlDraft())}
                  />
                  <CommitField
                    label="vLLM URL"
                    value={vllmUrlDraft()}
                    onInput={setVllmUrlDraft}
                    onCommit={() => commitField("vllmUrl", vllmUrlDraft())}
                  />
                </div>
                <p class="text-[10px] text-hd-ink3">
                  URL changes validate and save when you press Enter or leave the field.
                </p>
              </div>
              <Toggle
                small
                checked={s().autoStartBrain}
                onChange={(autoStartBrain) => props.onUpdate({ autoStartBrain })}
                label="Start the brain automatically"
              />
            </Card>

            <Card title="API keys (Windows Credential Manager)">
              <form onSubmit={handleSaveKeySubmit} class="space-y-2.5 py-2.5">
                <div class="flex items-end gap-2">
                  <div class="flex-1">
                    <SelectField
                      label="Key"
                      value={keyAccount()}
                      onChange={setKeyAccount}
                      options={KEY_ACCOUNTS.map((a) => ({ value: a.env, label: a.env }))}
                    />
                  </div>
                  <div class="pb-[5px]">
                    <Badge tone={selectedKeyPresent() ? "green" : "muted"}>
                      {selectedKeyPresent() ? "Saved" : "Not configured"}
                    </Badge>
                  </div>
                </div>
                <div class="flex items-center gap-2">
                  <div class="flex-1">
                    <TextField
                      type="password"
                      value={keyDraft()}
                      onInput={setKeyDraft}
                      placeholder={
                        selectedKeyPresent()
                          ? "Paste new key to replace (write-only)"
                          : "Paste key (write-only)"
                      }
                    />
                  </div>
                  <Button
                    type="submit"
                    size="sm"
                    variant="primary"
                    class="rounded-full px-3.5"
                    disabled={!keyDraft().trim()}
                  >
                    Save
                  </Button>
                  <Show when={selectedKeyPresent() && props.onDeleteKey}>
                    <SecondaryButton
                      class="rounded-full bg-white/[0.06] border-transparent hover:bg-white/[0.11]"
                      onClick={() => props.onDeleteKey?.(selectedKeyProvider())}
                    >
                      <Trash2 class="h-3 w-3" /> Remove
                    </SecondaryButton>
                  </Show>
                </div>
                <p class="text-[10px] text-hd-ink3">
                  Stored encrypted in Windows Credential Manager and never returned to the UI.
                </p>
              </form>
            </Card>
          </Show>

          {/* SAFETY */}
          <Show when={pane() === "safety"}>
            <Card title="Confirmations & input">
              <Toggle
                small
                checked={s().confirmations}
                onChange={(confirmations) => props.onUpdate({ confirmations })}
                label="Ask before sending, deleting, paying or passwords"
                description="Off still asks before quitting an app or closing a window or tab."
              />
              <Row
                label="Countdown"
                hint="Time before auto-cancelling when you don't click Now."
              >
                <Stepper
                  value={s().countdownS}
                  min={1}
                  max={10}
                  suffix=" s"
                  onChange={(countdownS) => props.onUpdate({ countdownS })}
                />
              </Row>
              <Toggle
                small
                checked={s().driveAllowed}
                onChange={(driveAllowed) => props.onUpdate({ driveAllowed })}
                label="Allow Drive mode"
                description="Uses your real mouse and keyboard. Esc twice stops immediately."
              />
              <Row label="Kill switch">
                <div class="flex items-center gap-1.5">
                  <Keycap>Esc</Keycap>
                  <Keycap>Esc</Keycap>
                  <span class="ml-1 text-[10.5px] text-hd-ink3">always on</span>
                </div>
              </Row>
              <Row
                label="Pointer tolerance"
                hint="Assistive ignores minor drift; deliberate moves still pause."
              >
                <div class="w-[190px]">
                  <SegmentedControl
                    compact
                    ariaLabel="Pointer tolerance"
                    value={s().pointerTolerance}
                    onChange={(pointerTolerance) => props.onUpdate({ pointerTolerance })}
                    options={[
                      { value: "normal", label: "Normal" },
                      { value: "assistive", label: "Assistive" },
                    ]}
                  />
                </div>
              </Row>
            </Card>
          </Show>

          {/* SHORTCUTS */}
          <Show when={pane() === "shortcuts"}>
            <Card title="Keyboard shortcuts">
              <Row label="Talk (push to talk)" hint="Hold from any Windows app. Esc cancels recording.">
                <ShortcutRecorder
                  value={s().pttShortcut}
                  onChange={(pttShortcut) => props.onUpdate({ pttShortcut })}
                />
              </Row>
              <Row label="Stop everything" hint="Global kill switch in every mode.">
                <div class="flex items-center gap-1">
                  <Keycap>Esc</Keycap>
                  <Keycap>Esc</Keycap>
                </div>
              </Row>
            </Card>

            <Card title="MCP snippets">
              <div class="space-y-2 py-2.5">
                <For each={MCP_SNIPPETS}>
                  {(row) => (
                    <div class="rounded-[10px] bg-black/35 px-3 py-2.5 ring-1 ring-white/[0.06]">
                      <div class="mb-1 flex items-center justify-between">
                        <span class="text-[10.5px] font-medium text-hd-ink2">{row.name}</span>
                        <button
                          type="button"
                          onClick={() => copySnippet(row.id, row.cmd)}
                          class="inline-flex items-center gap-1 text-[10px] text-hd-ink3 hover:text-hd-ink cursor-pointer"
                        >
                          {copiedId() === row.id ? (
                            <Check class="h-3 w-3 text-hd-canopy" />
                          ) : (
                            <Copy class="h-3 w-3" />
                          )}
                          {copiedId() === row.id ? "Copied" : "Copy"}
                        </button>
                      </div>
                      <code class="block truncate text-[10.5px] text-hd-canopy-hi">{row.cmd}</code>
                    </div>
                  )}
                </For>
              </div>
            </Card>
          </Show>

          {/* PRIVACY */}
          <Show when={pane() === "privacy"}>
            <Card title="What leaves your PC">
              <Row label="Share">
                <div class="w-[216px]">
                  <SegmentedControl
                    compact
                    ariaLabel="Capture scope"
                    value={s().captureScope}
                    onChange={(captureScope) => props.onUpdate({ captureScope })}
                    options={[
                      { value: "screen", label: "Whole screen" },
                      { value: "app", label: "Private app" },
                    ]}
                  />
                </div>
              </Row>
              <Toggle
                small
                checked={s().hidePasswordManagers}
                onChange={(hidePasswordManagers) => props.onUpdate({ hidePasswordManagers })}
                label="Hide password managers"
                description="Masks 1Password, Bitwarden, KeePassXC, Dashlane, LastPass, and Credential Manager."
              />
              <div class="grid grid-cols-2 gap-4 py-2">
                <CompactToggle
                  label="In-session local memory"
                  checked={s().memoryEnabled}
                  onChange={(memoryEnabled) => props.onUpdate({ memoryEnabled })}
                />
                <CompactToggle
                  label="Local JSONL timing logs"
                  checked={s().logSessions}
                  onChange={(logSessions) => props.onUpdate({ logSessions })}
                />
              </div>
            </Card>

            <Card title="Excluded apps">
              <form onSubmit={handleAddExcluded} class="space-y-2.5 py-2.5">
                <Show
                  when={s().excludedApps.length > 0}
                  fallback={
                    <p class="text-[11px] text-hd-ink3">
                      No custom excluded apps yet. Password managers are already protected above.
                    </p>
                  }
                >
                  <div class="flex flex-wrap gap-1.5">
                    <For each={s().excludedApps}>
                      {(exe) => (
                        <Badge tone="muted" class="rounded-full px-2 py-0.5">
                          <span>{exe}</span>
                          <button
                            type="button"
                            aria-label={`Remove ${exe}`}
                            onClick={() =>
                              props.onUpdate({
                                excludedApps: s().excludedApps.filter((a) => a !== exe),
                              })
                            }
                            class="hover:text-hd-cutaway cursor-pointer"
                          >
                            <X class="h-2.5 w-2.5" />
                          </button>
                        </Badge>
                      )}
                    </For>
                  </div>
                </Show>
                <div class="flex gap-2">
                  <div class="flex-1">
                    <TextField
                      value={excludedInput()}
                      placeholder="MyVault.exe"
                      onInput={setExcludedInput}
                    />
                  </div>
                  <Button
                    type="submit"
                    size="sm"
                    variant="secondary"
                    class="rounded-full px-3"
                    disabled={!excludedInput().trim()}
                  >
                    <Plus class="h-3 w-3" /> Add
                  </Button>
                </div>
              </form>
            </Card>
          </Show>

          {/* ABOUT */}
          <Show when={pane() === "about"}>
            <Card title="HellDive">
              <Row label="Version">
                <span class="text-[11.5px] font-medium text-hd-ink2">0.1.0 (windows-x86_64)</span>
              </Row>
              <Row label="License">
                <span class="text-[11.5px] font-medium text-hd-ink2">Apache-2.0</span>
              </Row>
              <Toggle
                small
                checked={s().autoUpdateCheck}
                onChange={(autoUpdateCheck) => props.onUpdate({ autoUpdateCheck })}
                label="Daily signed update check (opt-in)"
              />
              <Row label="Signed updates">
                <div class="flex flex-col items-end gap-1">
                  <div class="flex items-center gap-1.5">
                    <SecondaryButton
                      class="rounded-full bg-white/[0.06] border-transparent hover:bg-white/[0.11]"
                      onClick={() => void handleCheckUpdates()}
                      disabled={checkingUpdate()}
                    >
                      <Download class="h-3 w-3" />{" "}
                      {checkingUpdate() ? "Checking..." : "Check for updates"}
                    </SecondaryButton>
                    <Show when={updateAvailable()}>
                      <Button
                        size="sm"
                        variant="primary"
                        class="rounded-full"
                        onClick={() => void handleInstallUpdate()}
                        disabled={checkingUpdate()}
                      >
                        Install update
                      </Button>
                    </Show>
                  </div>
                  <Show when={updateStatus()}>
                    {(msg) => <span class="text-[10.5px] text-hd-ink3">{msg()}</span>}
                  </Show>
                </div>
              </Row>
              <Row label="Diagnostics">
                <SecondaryButton
                  class="rounded-full bg-white/[0.06] border-transparent hover:bg-white/[0.11]"
                  onClick={props.onCopyReport}
                >
                  <Copy class="h-3 w-3" /> Copy sanitized report
                </SecondaryButton>
              </Row>
            </Card>
          </Show>
        </div>
      </main>
    </div>
  );
}

function Card(props: { title: string; children: any }) {
  return (
    <section>
      <h3 class="mb-1.5 px-1 text-[10px] font-semibold uppercase tracking-[0.06em] text-hd-ink3">
        {props.title}
      </h3>
      <div class="divide-y divide-white/[0.05] rounded-[14px] bg-white/[0.038] px-4 py-0.5 ring-1 ring-white/[0.06]">
        {props.children}
      </div>
    </section>
  );
}

function Row(props: { label: string; hint?: string; children: any }) {
  return (
    <div class="flex items-center justify-between gap-4 py-2">
      <div class="min-w-0">
        <div class="text-[12px] font-medium text-hd-ink">{props.label}</div>
        <Show when={props.hint}>
          <div class="mt-0.5 text-[10.5px] text-hd-ink3">{props.hint}</div>
        </Show>
      </div>
      <div class="shrink-0">{props.children}</div>
    </div>
  );
}

function CompactToggle(props: {
  label: string;
  hint?: string;
  checked: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <div class="flex items-center justify-between gap-2.5">
      <div class="min-w-0">
        <div class="truncate text-[11.5px] font-medium text-hd-ink">{props.label}</div>
        <Show when={props.hint}>
          <div class="truncate text-[10px] text-hd-ink3">{props.hint}</div>
        </Show>
      </div>
      <Toggle
        small
        ariaLabel={props.label}
        checked={props.checked}
        onChange={props.onChange}
      />
    </div>
  );
}

function CommitField(props: {
  label: string;
  value: string;
  placeholder?: string;
  onInput: (val: string) => void;
  onCommit: () => void;
}) {
  return (
    <label class="block">
      <span class="mb-1 block text-[11px] font-medium text-hd-ink2">{props.label}</span>
      <input
        type="text"
        value={props.value}
        placeholder={props.placeholder}
        onInput={(e) => props.onInput(e.currentTarget.value)}
        onBlur={props.onCommit}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            props.onCommit();
          }
        }}
        class="h-[30px] w-full rounded-[8px] border border-[var(--hd-hairline-strong)] bg-black/35 px-2.5 text-[11.5px] text-hd-ink placeholder:text-hd-ink3 focus:border-hd-canopy focus:outline-none transition-colors"
      />
    </label>
  );
}
