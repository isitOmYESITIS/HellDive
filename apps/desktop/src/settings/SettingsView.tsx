import { For, Show, createSignal } from "solid-js";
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
  Settings,
  Shield,
  Trash2,
  X,
} from "lucide-solid";
import type { AgentMode, AppSettings, LocalSpeechModel, UiSnapshot } from "../shared/types";
import { PROVIDER_CATALOG, checkForUpdates, installUpdate } from "../shared/ipc";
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

const PANES: Array<{ id: Pane; label: string; icon: typeof Settings }> = [
  { id: "general", label: "General", icon: Settings },
  { id: "voice", label: "Voice", icon: Mic },
  { id: "models", label: "Models", icon: Cpu },
  { id: "safety", label: "Safety", icon: Shield },
  { id: "shortcuts", label: "Shortcuts", icon: Keyboard },
  { id: "privacy", label: "Privacy", icon: Lock },
  { id: "about", label: "About", icon: Info },
];

export function SettingsView(props: {
  snapshot: UiSnapshot;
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

  const s = () => props.snapshot.settings;
  const activePane = () => PANES.find((p) => p.id === pane()) ?? PANES[0];

  const copySnippet = (id: string, text: string) => {
    navigator.clipboard?.writeText(text).catch(() => {});
    setCopiedId(id);
    setTimeout(() => setCopiedId(null), 1500);
  };

  return (
    <div class="hd-popover-shell flex h-[540px] w-full max-w-[740px] overflow-hidden rounded-[12px] text-hd-ink">
      {/* Clean borderless-icon sidebar */}
      <aside class="flex w-[176px] shrink-0 flex-col border-r border-[var(--hd-hairline)] bg-hd-sunken p-[10px]">
        <div class="mb-[8px] px-[8px] text-[10px] font-medium uppercase tracking-[0.06em] text-hd-ink3">
          Settings
        </div>
        <nav aria-label="Settings panes" class="space-y-[2px]">
          <For each={PANES}>
            {(item) => {
              const Icon = item.icon;
              const active = () => pane() === item.id;
              return (
                <button
                  type="button"
                  aria-current={active() ? "page" : undefined}
                  onClick={() => setPane(item.id)}
                  class={`flex h-[28px] w-full items-center gap-[8px] rounded-[6px] px-[8px] text-[11.5px] transition-colors cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-hd-canopy/70 ${
                    active()
                      ? "bg-hd-elevated font-semibold text-hd-ink"
                      : "font-medium text-hd-ink2 hover:bg-hd-hover/60 hover:text-hd-ink"
                  }`}
                >
                  <Icon
                    class={`h-[13px] w-[13px] shrink-0 ${
                      active() ? "text-hd-canopy" : "text-hd-ink3"
                    }`}
                  />
                  <span class="truncate">{item.label}</span>
                </button>
              );
            }}
          </For>
        </nav>

        <div class="mt-auto border-t border-[var(--hd-hairline)] px-2 pt-2.5 text-[9.5px] leading-relaxed text-hd-ink3">
          Zero telemetry.
          <br />
          Keys in Credential Manager.
        </div>
      </aside>

      {/* Content */}
      <main class="flex flex-1 flex-col overflow-hidden bg-hd-surface">
        <header class="border-b border-[var(--hd-hairline)] px-[22px] py-[14px]">
          <h2 class="text-[16px] font-semibold tracking-[-0.02em] text-hd-ink">
            {activePane().label}
          </h2>
        </header>

        <div class="flex-1 overflow-y-auto px-[22px] py-[18px] space-y-[18px]">
          {/* GENERAL */}
          <Show when={pane() === "general"}>
            <Group label="Behaviour">
              <Row label="Input mode">
                <div class="w-[310px]">
                  <ModeSegments
                    mode={props.snapshot.mode}
                    driveAllowed={s().driveAllowed}
                    onChange={props.onModeChange}
                  />
                </div>
              </Row>
              <div class="py-2.5">
                <div class="flex items-center justify-between gap-3">
                  <span class="text-[12px] font-medium text-hd-ink">Speed</span>
                  <div class="flex items-center gap-2">
                    <span class="text-[10.5px] text-hd-ink3">Careful</span>
                    <input
                      type="range"
                      min="0"
                      max="1"
                      step="0.5"
                      value={s().speed}
                      aria-label="Speed"
                      onInput={(e) => props.onUpdate({ speed: Number(e.currentTarget.value) })}
                      class="w-[120px] accent-[#22c55e] cursor-pointer"
                    />
                    <span class="text-[10.5px] text-hd-ink3">Fast</span>
                  </div>
                </div>
                <p class="mt-0.5 text-[10.5px] text-hd-ink3">
                  Careful waits for the screen to settle after every step.
                </p>
              </div>
              <Toggle
                small
                checked={s().showFloatingDot}
                onChange={(showFloatingDot) => props.onUpdate({ showFloatingDot })}
                label="Show floating dot"
                description="Drag anywhere to leave it on screen; clicks expand with the 420 ms Genie animation."
              />
              <Show when={s().showFloatingDot}>
                <Row label="Dot position">
                  <SecondaryButton onClick={() => props.onUpdate({ dotX: 0.96, dotY: 0.78 })}>
                    Reset to corner
                  </SecondaryButton>
                </Row>
              </Show>
              <Toggle
                small
                checked={s().showBuddy}
                onChange={(showBuddy) => props.onUpdate({ showBuddy })}
                label="Show companion mark"
              />
              <Toggle
                small
                checked={s().followCursor}
                onChange={(followCursor) => props.onUpdate({ followCursor })}
                label="Follow cursor when idle"
              />
            </Group>

            <Group label="Drawing on screen">
              <Toggle
                small
                checked={s().drawingOn}
                onChange={(drawingOn) => props.onUpdate({ drawingOn })}
                label="Let HellDive draw on screen"
                description="Boxes, arrows, numbered steps, notes and answers. Esc clears them."
              />
              <Toggle
                small
                checked={s().drawVisible}
                onChange={(drawVisible) => props.onUpdate({ drawVisible })}
                label="Let the model see its drawings"
                description="Off keeps the overlay excluded via WDA_EXCLUDEFROMCAPTURE."
              />
              <Row label="Pointer speed">
                <div class="w-[190px]">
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
            </Group>

            <Group label="Startup">
              <Toggle
                small
                checked={s().autostart}
                onChange={(autostart) => props.onUpdate({ autostart })}
                label="Launch HellDive on Windows startup"
              />
              <Toggle
                small
                checked={s().autoStartBrain}
                onChange={(autoStartBrain) => props.onUpdate({ autoStartBrain })}
                label="Start the brain automatically"
              />
            </Group>

            <Group label="Setup">
              <Row label="Onboarding">
                <SecondaryButton onClick={props.onRunOnboarding}>Run again</SecondaryButton>
              </Row>
            </Group>
          </Show>

          {/* VOICE */}
          <Show when={pane() === "voice"}>
            <Group label="Speech-to-text">
              <div class="space-y-2.5 py-2.5">
                <div class="grid gap-2.5 sm:grid-cols-2">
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
                  <TextField
                    label="Language (ISO 639-1)"
                    value={s().sttLanguage}
                    placeholder="auto"
                    onInput={(sttLanguage) => props.onUpdate({ sttLanguage })}
                  />
                </div>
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
            </Group>

            <Group label="On-device speech models">
              <For each={props.snapshot.speechModels}>
                {(m) => (
                  <div class="flex items-center justify-between gap-3 py-2.5">
                    <div class="min-w-0">
                      <div class="flex items-center gap-1.5">
                        <span class="text-[12px] font-medium text-hd-ink">{m.name}</span>
                        <Show when={m.recommended}>
                          <Badge>Recommended</Badge>
                        </Show>
                      </div>
                      <div class="text-[10.5px] text-hd-ink3">
                        {m.sizeLabel} · {m.languages}
                      </div>
                    </div>
                    <Show
                      when={m.status === "installed"}
                      fallback={
                        <SecondaryButton onClick={() => props.onInstallSpeech(m.id)}>
                          <Download class="h-3 w-3" /> Get
                        </SecondaryButton>
                      }
                    >
                      <div class="flex items-center gap-2">
                        <Badge>Active</Badge>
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
            </Group>

            <Group label="Spoken replies">
              <Toggle
                small
                checked={s().speakReplies}
                onChange={(speakReplies) => props.onUpdate({ speakReplies })}
                label="Speak replies out loud"
                description="Press talk shortcut or Esc to interrupt playback immediately."
              />
            </Group>
          </Show>

          {/* MODELS */}
          <Show when={pane() === "models"}>
            <Group label="Brain">
              <Row label="Provider and model">
                <div class="flex items-center gap-2">
                  <div class="w-[126px]">
                    <SelectField
                      value={s().provider}
                      onChange={(provider) => props.onUpdate({ provider })}
                      options={PROVIDER_CATALOG.map((p) => ({ value: p.id, label: p.name }))}
                    />
                  </div>
                  <div class="w-[180px]">
                    <TextField
                      value={s().model}
                      onInput={(model) => props.onUpdate({ model })}
                    />
                  </div>
                </div>
              </Row>
              <Toggle
                small
                checked={s().autoStartBrain}
                onChange={(autoStartBrain) => props.onUpdate({ autoStartBrain })}
                label="Start the brain automatically"
              />
              <div class="grid gap-2.5 py-2.5 sm:grid-cols-2">
                <TextField
                  label="Fast decider"
                  value={s().decider}
                  onInput={(decider) => props.onUpdate({ decider })}
                />
                <TextField
                  label="Ollama URL"
                  value={s().ollamaUrl}
                  onInput={(ollamaUrl) => props.onUpdate({ ollamaUrl })}
                />
                <TextField
                  label="LM Studio URL"
                  value={s().lmstudioUrl}
                  onInput={(lmstudioUrl) => props.onUpdate({ lmstudioUrl })}
                />
                <TextField
                  label="vLLM URL"
                  value={s().vllmUrl}
                  onInput={(vllmUrl) => props.onUpdate({ vllmUrl })}
                />
              </div>
            </Group>

            <Group label="API keys (Windows Credential Manager)">
              <div class="space-y-2.5 py-2.5">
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
                    size="sm"
                    variant="primary"
                    disabled={!keyDraft().trim()}
                    onClick={() => {
                      const trimmed = keyDraft().trim();
                      if (!trimmed) return;
                      props.onSaveKey(selectedKeyProvider(), trimmed);
                      setKeyDraft("");
                    }}
                  >
                    Save
                  </Button>
                  <Show when={selectedKeyPresent() && props.onDeleteKey}>
                    <SecondaryButton onClick={() => props.onDeleteKey?.(selectedKeyProvider())}>
                      <Trash2 class="h-3 w-3" /> Remove
                    </SecondaryButton>
                  </Show>
                </div>
                <p class="text-[10.5px] leading-relaxed text-hd-ink3">
                  Stored encrypted in Windows Credential Manager and never returned to the UI.
                </p>
              </div>
            </Group>
          </Show>

          {/* SAFETY */}
          <Show when={pane() === "safety"}>
            <Group label="Confirmations & input">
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
                <span class="text-[11px] text-hd-ink2">Esc twice, always on</span>
              </Row>
              <div class="space-y-1.5 py-2.5">
                <div class="flex items-center justify-between gap-3">
                  <span class="text-[12px] font-medium text-hd-ink">Pointer tolerance</span>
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
                </div>
                <p class="text-[10.5px] text-hd-ink3">
                  Assistive ignores minor pointer drift while deliberate moves still pause.
                </p>
              </div>
            </Group>
          </Show>

          {/* SHORTCUTS */}
          <Show when={pane() === "shortcuts"}>
            <Group label="Keyboard shortcuts">
              <Row label="Talk (push to talk)" hint="Hold from any Windows app.">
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
            </Group>

            <Group label="MCP snippets">
              <div class="space-y-2 py-2.5">
                <For
                  each={[
                    { id: "claude", name: "Claude Code", cmd: "claude mcp add helldive -- helldive mcp" },
                    {
                      id: "cursor",
                      name: "Cursor",
                      cmd: '{ "mcpServers": { "helldive": { "command": "helldive", "args": ["mcp"] } } }',
                    },
                  ]}
                >
                  {(row) => (
                    <div class="rounded-[6px] border border-[var(--hd-hairline)] bg-hd-void p-2.5">
                      <div class="mb-1 flex items-center justify-between">
                        <span class="text-[10.5px] font-medium text-hd-ink2">{row.name}</span>
                        <button
                          type="button"
                          onClick={() => copySnippet(row.id, row.cmd)}
                          class="inline-flex items-center gap-1 text-[10px] text-hd-ink3 hover:text-hd-ink cursor-pointer"
                        >
                          {copiedId() === row.id ? <Check class="h-3 w-3 text-hd-canopy" /> : <Copy class="h-3 w-3" />}
                          {copiedId() === row.id ? "Copied" : "Copy"}
                        </button>
                      </div>
                      <code class="block truncate text-[10.5px] text-hd-canopy-hi">{row.cmd}</code>
                    </div>
                  )}
                </For>
              </div>
            </Group>
          </Show>

          {/* PRIVACY */}
          <Show when={pane() === "privacy"}>
            <Group label="What leaves your PC">
              <Row label="Share">
                <div class="w-[210px]">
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
              <Toggle
                small
                checked={s().memoryEnabled}
                onChange={(memoryEnabled) => props.onUpdate({ memoryEnabled })}
                label="In-session local memory"
              />
              <Toggle
                small
                checked={s().logSessions}
                onChange={(logSessions) => props.onUpdate({ logSessions })}
                label="Write local JSONL timing logs"
              />
            </Group>

            <Group label="Excluded apps">
              <div class="space-y-2 py-2.5">
                <div class="flex flex-wrap gap-1.5">
                  <For each={s().excludedApps}>
                    {(exe) => (
                      <Badge tone="muted">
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
                <div class="flex gap-2">
                  <div class="flex-1">
                    <TextField
                      value={excludedInput()}
                      placeholder="MyVault.exe"
                      onInput={setExcludedInput}
                    />
                  </div>
                  <SecondaryButton
                    onClick={() => {
                      const exe = excludedInput().trim();
                      if (!exe || s().excludedApps.includes(exe)) return;
                      props.onUpdate({ excludedApps: [...s().excludedApps, exe] });
                      setExcludedInput("");
                    }}
                  >
                    <Plus class="h-3 w-3" /> Add
                  </SecondaryButton>
                </div>
              </div>
            </Group>
          </Show>

          {/* ABOUT */}
          <Show when={pane() === "about"}>
            <Group label="HellDive">
              <Row label="Version">
                <span class="text-[11px] text-hd-ink2">0.1.0 (windows-x86_64)</span>
              </Row>
              <Row label="License">
                <span class="text-[11px] text-hd-ink2">Apache-2.0</span>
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
                      onClick={() => void handleCheckUpdates()}
                      disabled={checkingUpdate()}
                    >
                      <Download class="h-3 w-3" />{" "}
                      {checkingUpdate() ? "Checking..." : "Check for updates"}
                    </SecondaryButton>
                    <Show when={updateAvailable()}>
                      <Button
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
                <SecondaryButton onClick={props.onCopyReport}>
                  <Copy class="h-3 w-3" /> Copy sanitized report
                </SecondaryButton>
              </Row>
            </Group>
          </Show>
        </div>
      </main>
    </div>
  );
}

function Group(props: { label: string; children: any }) {
  return (
    <section>
      <h3 class="mb-[6px] px-[2px] text-[10px] font-medium uppercase tracking-[0.06em] text-hd-ink3">
        {props.label}
      </h3>
      <div class="divide-y divide-[var(--hd-hairline)] rounded-[8px] border border-[var(--hd-hairline)] bg-hd-sunken px-[14px]">
        {props.children}
      </div>
    </section>
  );
}

function Row(props: { label: string; hint?: string; children: any }) {
  return (
    <div class="flex items-center justify-between gap-4 py-2.5">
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
