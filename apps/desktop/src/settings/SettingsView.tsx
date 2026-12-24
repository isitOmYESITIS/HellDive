import { For, Show, createSignal } from "solid-js";
import {
  Check,
  Copy,
  Cpu,
  Download,
  Keyboard,
  Mic,
  Plus,
  RefreshCw,
  Shield,
  ShieldAlert,
  Trash2,
  X,
} from "lucide-solid";
import type { AppSettings, LocalSpeechModel, UiSnapshot } from "../shared/types";
import { PROVIDER_CATALOG } from "../shared/ipc";
import { HellDiveMark } from "../shared/components/HellDiveMark";
import {
  Badge,
  Button,
  SectionCard,
  SegmentedControl,
  SelectField,
  ShortcutRecorder,
  TextField,
  Toggle,
} from "../shared/components/Primitives";

type Tab = "models" | "voice" | "privacy" | "safety" | "advanced";

const TABS: Array<{ id: Tab; label: string; icon: typeof Cpu }> = [
  { id: "models", label: "Models", icon: Cpu },
  { id: "voice", label: "Voice", icon: Mic },
  { id: "privacy", label: "Privacy", icon: Shield },
  { id: "safety", label: "Safety", icon: ShieldAlert },
  { id: "advanced", label: "Brain & MCP", icon: Keyboard },
];

export function SettingsView(props: {
  snapshot: UiSnapshot;
  onUpdate: (patch: Partial<AppSettings>) => void;
  onSaveKey: (provider: string, key: string) => void;
  onInstallSpeech: (id: LocalSpeechModel["id"]) => void;
  onRemoveSpeech: (id: LocalSpeechModel["id"]) => void;
  onCopyReport: () => void;
}) {
  const [tab, setTab] = createSignal<Tab>("models");
  const [keyDraft, setKeyDraft] = createSignal("");
  const [excludedInput, setExcludedInput] = createSignal("");
  const [copiedId, setCopiedId] = createSignal<string | null>(null);

  const s = () => props.snapshot.settings;

  const copySnippet = (id: string, text: string) => {
    navigator.clipboard?.writeText(text).catch(() => {});
    setCopiedId(id);
    setTimeout(() => setCopiedId(null), 1500);
  };

  return (
    <div class="hd-panel flex h-[600px] w-full max-w-[820px] overflow-hidden rounded-2xl text-hd-green-50">
      {/* Sidebar */}
      <aside class="flex w-[200px] shrink-0 flex-col border-r border-[var(--hd-border)] bg-hd-void/85 p-3">
        <div class="mb-4 flex items-center gap-2.5 px-2 pt-1">
          <HellDiveMark size={24} />
          <div>
            <div class="text-sm font-semibold text-hd-green-50 leading-none">Settings</div>
            <div class="mt-0.5 text-[10px] font-mono text-hd-muted">HellDive 0.1.0</div>
          </div>
        </div>

        <nav aria-label="Settings sections" class="space-y-1">
          <For each={TABS}>
            {(item) => {
              const Icon = item.icon;
              const active = () => tab() === item.id;
              return (
                <button
                  type="button"
                  onClick={() => setTab(item.id)}
                  class={`flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-[13px] font-medium transition-all cursor-pointer ${
                    active()
                      ? "bg-hd-green-500/18 text-hd-green-100 border border-hd-green-400/35"
                      : "text-hd-sage border border-transparent hover:bg-hd-green-500/8 hover:text-hd-green-200"
                  }`}
                >
                  <Icon class={`h-4 w-4 ${active() ? "text-hd-green-400" : "text-hd-muted"}`} />
                  <span>{item.label}</span>
                </button>
              );
            }}
          </For>
        </nav>

        <div class="mt-auto rounded-lg border border-[var(--hd-border)] bg-hd-black/80 p-2.5 text-[10.5px] text-hd-sage">
          <div class="font-medium text-hd-green-300">Zero telemetry</div>
          <div class="mt-0.5">Keys stay in Windows Credential Manager.</div>
        </div>
      </aside>

      {/* Main Content */}
      <main class="flex-1 overflow-y-auto bg-hd-base/60 p-5 space-y-4">
        {/* MODELS */}
        <Show when={tab() === "models"}>
          <SectionCard
            title="Planner & Credential Manager"
            subtitle="Choose any provider — zero vendor SDKs, keys stored write-only in Windows Credential Manager."
          >
            <div class="grid gap-3 sm:grid-cols-2">
              <SelectField
                label="Provider"
                value={s().provider}
                onChange={(provider) => props.onUpdate({ provider })}
                options={PROVIDER_CATALOG.map((p) => ({ value: p.id, label: p.name }))}
              />
              <TextField
                label="Model"
                value={s().model}
                mono
                onInput={(model) => props.onUpdate({ model })}
              />
            </div>

            <div class="mt-3 flex items-end gap-2">
              <div class="flex-1">
                <TextField
                  label="Update API key (write-only)"
                  type="password"
                  mono
                  value={keyDraft()}
                  onInput={setKeyDraft}
                  placeholder={
                    props.snapshot.hasKeyForProvider[s().provider]
                      ? "Key present in Credential Manager"
                      : "Paste API key…"
                  }
                />
              </div>
              <Button
                variant="primary"
                disabled={!keyDraft().trim()}
                onClick={() => {
                  props.onSaveKey(s().provider, keyDraft().trim());
                  setKeyDraft("");
                }}
              >
                Save key
              </Button>
            </div>
          </SectionCard>

          <SectionCard title="Fast Decider, Live & Pointer Lane">
            <div class="grid gap-3 sm:grid-cols-2">
              <TextField
                label="Safety / fast decider"
                value={s().decider}
                mono
                onInput={(decider) => props.onUpdate({ decider })}
                hint="Use local for 100% offline checks."
              />
              <TextField
                label="Live realtime provider"
                value={s().liveProvider}
                mono
                onInput={(liveProvider) => props.onUpdate({ liveProvider })}
              />
              <TextField
                label="Grounding model"
                value={s().grounder}
                mono
                onInput={(grounder) => props.onUpdate({ grounder })}
              />
              <TextField
                label="Optional Dexter-1 pointer URL"
                value={s().dexterUrl}
                mono
                placeholder="wss://host:port/ws"
                onInput={(dexterUrl) => props.onUpdate({ dexterUrl })}
              />
            </div>
          </SectionCard>

          <SectionCard title="Local Server (Ollama)">
            <TextField
              label="Base URL"
              value={s().ollamaUrl}
              mono
              onInput={(ollamaUrl) => props.onUpdate({ ollamaUrl })}
            />
            <div class="mt-2 border-t border-[var(--hd-border)]">
              <Toggle
                checked={s().ollamaThink}
                onChange={(ollamaThink) => props.onUpdate({ ollamaThink })}
                label="Keep thinking enabled"
                description="Off by default so local vision models stream action lines faster."
              />
            </div>
          </SectionCard>
        </Show>

        {/* VOICE */}
        <Show when={tab() === "voice"}>
          <SectionCard title="Push to Talk & Speech-to-Text">
            <div class="flex items-center justify-between gap-4 pb-3 border-b border-[var(--hd-border)]">
              <div>
                <div class="text-[13px] font-medium text-hd-green-100">Talk shortcut</div>
                <div class="text-xs text-hd-sage">Hold from any Windows app to speak.</div>
              </div>
              <ShortcutRecorder
                value={s().pttShortcut}
                onChange={(pttShortcut) => props.onUpdate({ pttShortcut })}
              />
            </div>

            <div class="mt-3 grid gap-3 sm:grid-cols-2">
              <SelectField
                label="STT mode"
                value={s().sttMode}
                onChange={(sttMode) => props.onUpdate({ sttMode })}
                options={[
                  { value: "cloud", label: "Cloud STT (OpenAI / DeepSeek / Gemini)" },
                  { value: "on-device", label: "On-device ONNX (stays on PC)" },
                  { value: "whisper-local", label: "whisper.cpp loopback (127.0.0.1)" },
                  { value: "off", label: "Off" },
                ]}
              />
              <TextField
                label="Language (ISO 639-1)"
                value={s().sttLanguage}
                mono
                placeholder="auto (or en, es, fr, hi…)"
                onInput={(sttLanguage) => props.onUpdate({ sttLanguage })}
              />
            </div>

            <div class="mt-3">
              <div class="mb-1.5 text-xs font-medium text-hd-green-200">Early transcription</div>
              <SegmentedControl
                ariaLabel="Early transcription mode"
                value={s().sttEarly}
                onChange={(sttEarly) => props.onUpdate({ sttEarly })}
                options={[
                  { value: "auto", label: "Auto (local only)" },
                  { value: "on", label: "On (all)" },
                  { value: "off", label: "Off" },
                ]}
              />
            </div>
          </SectionCard>

          <SectionCard
            title="On-Device Speech Models"
            subtitle="Pinned Hugging Face revisions verified by SHA-256. Live mode stays off while active."
          >
            <div class="space-y-2">
              <For each={props.snapshot.speechModels}>
                {(m) => (
                  <div class="flex items-center justify-between gap-3 rounded-lg border border-[var(--hd-border)] bg-hd-black/75 px-3 py-2.5">
                    <div class="min-w-0">
                      <div class="flex items-center gap-2">
                        <span class="text-[13px] font-medium text-hd-green-100">{m.name}</span>
                        <Show when={m.recommended}>
                          <Badge>Recommended</Badge>
                        </Show>
                      </div>
                      <div class="text-[11px] text-hd-sage">
                        {m.sizeLabel} · {m.languages}
                      </div>
                    </div>
                    <Show
                      when={m.status === "installed"}
                      fallback={
                        <Button size="sm" onClick={() => props.onInstallSpeech(m.id)}>
                          <Download class="h-3 w-3" /> Install
                        </Button>
                      }
                    >
                      <div class="flex items-center gap-2">
                        <Badge>Active</Badge>
                        <Button
                          size="sm"
                          variant="ghost"
                          title="Remove model"
                          onClick={() => props.onRemoveSpeech(m.id)}
                        >
                          <Trash2 class="h-3.5 w-3.5" />
                        </Button>
                      </div>
                    </Show>
                  </div>
                )}
              </For>
            </div>
          </SectionCard>

          <SectionCard title="Spoken Replies (TTS)">
            <Toggle
              checked={s().speakReplies}
              onChange={(speakReplies) => props.onUpdate({ speakReplies })}
              label="Speak replies out loud"
              description="Off by default. Press your talk shortcut or Esc to cut off playback immediately."
            />
            <Show when={s().speakReplies}>
              <div class="mt-2">
                <SelectField
                  label="Voice backend"
                  value={s().ttsBackend}
                  onChange={(ttsBackend) => props.onUpdate({ ttsBackend })}
                  options={[
                    { value: "windows-offline", label: "Windows offline voice (no key, no network)" },
                    { value: "openai", label: "OpenAI voice (optional cloud)" },
                  ]}
                />
              </div>
            </Show>
          </SectionCard>
        </Show>

        {/* PRIVACY */}
        <Show when={tab() === "privacy"}>
          <SectionCard title="Capture & Password Protection">
            <div class="mb-3">
              <div class="mb-1.5 text-xs font-medium text-hd-green-200">Default capture scope</div>
              <SegmentedControl
                ariaLabel="Default capture scope"
                value={s().captureScope}
                onChange={(captureScope) => props.onUpdate({ captureScope })}
                options={[
                  { value: "screen", label: "Whole screen" },
                  { value: "app", label: "Private mode (one app)" },
                ]}
              />
            </div>

            <div class="divide-y divide-[var(--hd-border)]">
              <Toggle
                checked={s().hidePasswordManagers}
                onChange={(hidePasswordManagers) => props.onUpdate({ hidePasswordManagers })}
                label="Hide password manager windows"
                description="Blacks out 1Password, Bitwarden, KeePassXC, KeePass, Dashlane, LastPass, Proton Pass, and Credential Manager before encoding."
              />
              <Toggle
                checked={s().drawVisible}
                onChange={(drawVisible) => props.onUpdate({ drawVisible })}
                label="Let the model see its own drawings"
                description="Off by default (HellDive overlay uses WDA_EXCLUDEFROMCAPTURE)."
              />
              <Toggle
                checked={s().memoryEnabled}
                onChange={(memoryEnabled) => props.onUpdate({ memoryEnabled })}
                label="In-session local memory"
                description="Keeps recent user task context in RAM only (excluded from run logs)."
              />
            </div>

            <div class="mt-3 pt-3 border-t border-[var(--hd-border)]">
              <div class="mb-2 text-xs font-medium text-hd-green-200">Custom excluded apps</div>
              <div class="flex flex-wrap gap-1.5 mb-2">
                <For each={s().excludedApps}>
                  {(exe) => (
                    <Badge tone="muted">
                      <span class="font-mono">{exe}</span>
                      <button
                        type="button"
                        aria-label={`Remove ${exe}`}
                        class="ml-1 hover:text-hd-danger cursor-pointer"
                        onClick={() =>
                          props.onUpdate({
                            excludedApps: s().excludedApps.filter((a) => a !== exe),
                          })
                        }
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
                    mono
                    placeholder="MyVault.exe"
                    onInput={setExcludedInput}
                  />
                </div>
                <Button
                  size="sm"
                  onClick={() => {
                    const exe = excludedInput().trim();
                    if (!exe || s().excludedApps.includes(exe)) return;
                    props.onUpdate({ excludedApps: [...s().excludedApps, exe] });
                    setExcludedInput("");
                  }}
                >
                  <Plus class="h-3.5 w-3.5" /> Add
                </Button>
              </div>
            </div>
          </SectionCard>

          <SectionCard
            title="Per-app notes"
            subtitle="Sent only while that app is focused or targeted. Never weakens safety rules."
          >
            <Toggle
              checked={s().appNotesEnabled}
              onChange={(appNotesEnabled) => props.onUpdate({ appNotesEnabled })}
              label="Send per-app notes"
            />
            <div class="mt-2 space-y-2">
              <For each={props.snapshot.appNotes}>
                {(entry) => (
                  <div class="rounded-lg border border-[var(--hd-border)] bg-hd-black/75 p-2.5">
                    <div class="font-mono text-xs font-semibold text-hd-green-300">{entry.app}</div>
                    <ul class="mt-1 space-y-0.5 text-xs text-hd-sage">
                      <For each={entry.notes}>{(n) => <li>• {n}</li>}</For>
                    </ul>
                  </div>
                )}
              </For>
            </div>
          </SectionCard>
        </Show>

        {/* SAFETY */}
        <Show when={tab() === "safety"}>
          <SectionCard title="Input Control & Confirmations">
            <div class="divide-y divide-[var(--hd-border)]">
              <Toggle
                checked={s().driveAllowed}
                onChange={(driveAllowed) => props.onUpdate({ driveAllowed })}
                label="Allow Drive mode"
                description="Lets HellDive move your real mouse and send paced keyboard input. Move or type anytime to take over."
              />
              <Toggle
                checked={s().confirmations}
                onChange={(confirmations) => props.onUpdate({ confirmations })}
                label="Ask before irreversible actions"
                description="Sends, deletes, purchases, credentials, signatures, quitting apps, and closing windows/tabs."
              />
            </div>
            <div class="mt-3 rounded-lg border border-hd-green-500/25 bg-hd-green-950/50 px-3 py-2 text-xs text-hd-green-200">
              Even with confirmations off, <strong>credentials, payments, signatures, quit app,</strong>{" "}
              and <strong>close window/tab</strong> always ask first — and dangerous CMD/PowerShell
              commands stay hard-blocked.
            </div>
          </SectionCard>

          <SectionCard title="Pointer Tolerance">
            <SegmentedControl
              ariaLabel="Pointer takeover tolerance"
              value={s().pointerTolerance}
              onChange={(pointerTolerance) => props.onUpdate({ pointerTolerance })}
              options={[
                { value: "normal", label: "Normal (mouse / trackpad)" },
                { value: "assistive", label: "Assistive (head / gamepad drift)" },
              ]}
            />
            <p class="mt-2 text-xs text-hd-sage">
              Assistive mode ignores minor pointer drift while deliberate moves, clicks, or keys still
              pause HellDive immediately.
            </p>
          </SectionCard>
        </Show>

        {/* ADVANCED / BRAIN & MCP */}
        <Show when={tab() === "advanced"}>
          <SectionCard title="Desktop & Loopback Server">
            <div class="divide-y divide-[var(--hd-border)]">
              <Toggle
                checked={s().autostart}
                onChange={(autostart) => props.onUpdate({ autostart })}
                label="Launch HellDive on Windows startup"
              />
              <Toggle
                checked={s().wsServerEnabled}
                onChange={(wsServerEnabled) => props.onUpdate({ wsServerEnabled })}
                label="Enable loopback WebSocket server (/v1/session)"
                description="Binds strictly to 127.0.0.1 for CLI and external tools."
              />
              <Toggle
                checked={s().logSessions}
                onChange={(logSessions) => props.onUpdate({ logSessions })}
                label="Write local JSONL timing logs"
                description="Saved under %LOCALAPPDATA%\\HellDive\\runs. Typed text and frames are never stored."
              />
              <Toggle
                checked={s().autoUpdateCheck}
                onChange={(autoUpdateCheck) => props.onUpdate({ autoUpdateCheck })}
                label="Daily signed update check (opt-in)"
                description="Ed25519 verified against offline public key. Zero cookies or telemetry."
              />
            </div>
          </SectionCard>

          <SectionCard title="MCP Snippets (Local Agents)">
            <div class="space-y-2.5">
              <For
                each={[
                  { id: "claude", name: "Claude Code", cmd: "claude mcp add helldive -- helldive mcp" },
                  { id: "cursor", name: "Cursor (.cursor/mcp.json)", cmd: '{ "mcpServers": { "helldive": { "command": "helldive", "args": ["mcp"] } } }' },
                ]}
              >
                {(row) => (
                  <div class="rounded-lg border border-[var(--hd-border)] bg-hd-black/80 p-2.5">
                    <div class="mb-1 flex items-center justify-between">
                      <span class="text-[11px] font-medium text-hd-green-300">{row.name}</span>
                      <button
                        type="button"
                        onClick={() => copySnippet(row.id, row.cmd)}
                        class="inline-flex items-center gap-1 text-[10.5px] text-hd-sage hover:text-hd-green-200 cursor-pointer"
                      >
                        {copiedId() === row.id ? <Check class="h-3 w-3 text-hd-green-400" /> : <Copy class="h-3 w-3" />}
                        {copiedId() === row.id ? "Copied" : "Copy"}
                      </button>
                    </div>
                    <code class="block truncate font-mono text-[11px] text-hd-green-100">{row.cmd}</code>
                  </div>
                )}
              </For>
            </div>
          </SectionCard>

          <SectionCard title="Diagnostics & Updates">
            <div class="flex flex-wrap items-center gap-2">
              <Button onClick={props.onCopyReport}>
                <Copy class="h-3.5 w-3.5" />
                Copy sanitized report
              </Button>
              <Button variant="secondary" onClick={() => {}}>
                <RefreshCw class="h-3.5 w-3.5" />
                Check for updates
              </Button>
            </div>
          </SectionCard>
        </Show>
      </main>
    </div>
  );
}
