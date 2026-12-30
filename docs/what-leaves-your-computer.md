# What Leaves Your Computer

HellDive collects **zero remote telemetry** and has **no analytics SDK**. What leaves your Windows PC depends strictly on the provider, capture scope, and voice mode you choose.

## Planner Providers

| Provider | Leaves This PC? | Destination | Notes |
| :--- | :---: | :--- | :--- |
| **Demo** (`demo`) | No | None (offline) | Scripted dry-run responses; zero network calls. |
| **Ollama / LM Studio / vLLM** (loopback URL) | No | `127.0.0.1` / `localhost` / `::1` | Bypasses system proxies; stays on your machine. |
| **Ollama / LM Studio / vLLM** (remote `https://` URL) | Yes | Configured HTTPS host | Requires privacy disclosure consent; cleartext remote `http://` is rejected. |
| **OpenAI** (`openai`) | Yes | `https://api.openai.com:443` | Key strictly bound to official origin; sends `"store": false`. |
| **Anthropic** (`anthropic`) | Yes | `https://api.anthropic.com:443` | Key strictly bound to official origin; header auth only. |
| **Gemini** (`gemini`) | Yes | `https://generativelanguage.googleapis.com:443` | Key strictly bound to official origin; header auth, sends `"store": false`. |
| **OpenRouter** (`openrouter`) | Yes | `https://openrouter.ai:443` + upstream vendor | Key bound to official origin; requests Zero Data Retention routing and tracks upstream vendor name. |
| **Vercel AI Gateway** (`vercel`) | Yes | `https://ai-gateway.vercel.sh:443` + upstream vendor | Key bound to official origin; sends `zeroDataRetention: true` and `disallowPromptTraining: true`. |
| **DeepSeek** (`deepseek`) | Yes | `https://api.deepseek.com:443` | Key bound to official origin; thinking disabled and vision off by default. |

## Voice / Speech-to-Text

| Mode | Leaves This PC? | Notes |
| :--- | :---: | :--- |
| **Off** (`off`) | No | Text input only. |
| **On-device ONNX** (`on-device`) | No | Runs locally; Live mode is disabled while active. |
| **Loopback Whisper** (`whisper-local`) | No | Connects to loopback only; Live mode is disabled while active. |
| **Cloud STT** (`cloud`) | Yes | Mic audio is intended to be captured only while push-to-talk or Live is active. |

## What Always Stays Local

- **API keys:** Stored write-only via Windows Credential Manager (`CredWriteW`). Never returned to the WebView UI, never written to `readiness.json`, and scrubbed from `brain.log` and errors.
- **Typed text & secrets:** Redacted via `SharedRedactor` (`[REDACTED_SECRET]` / `[typed N chars: kind]`) before logging, storage, or diagnostic export.
- **Overlay:** Marked with `WDA_EXCLUDEFROMCAPTURE` by default so screenshots exclude HellDive's own UI and confirmation pill.
- **Diagnostics:** `%LOCALAPPDATA%\HellDive\readiness.json` contains boolean key presence only; `%LOCALAPPDATA%\HellDive\logs\brain.log` rotates at `1 MiB × 3` files max and stores scrubbed metadata only.
