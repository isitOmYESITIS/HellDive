# HellDive Wire Protocol v1 (`urn:helldive:protocol:v1`)

Single source of truth for control messages and binary media framing shared by:
- The zero-JSON in-process Rust bus (`helldive_protocol::InProcessBus`)
- Loopback WebSocket (`/v1/session`, default `ws://127.0.0.1:8765/v1/session`)
- CLI headless mode (`helldive-cli`) and MCP bridges (`helldive-server`)

The machine-readable schema lives at [helldive-protocol.v1.json](./helldive-protocol.v1.json) (JSON Schema Draft 2020-12). Every event example in `$defs` is verified directly against the Rust enums by `crates/protocol/tests/schema_sync.rs`.

## Envelope Format

All JSON control messages use a tagged `type` + `data` layout with optional envelope metadata:

```json
{
  "id": "req_1",
  "session": "s_1",
  "ts": 12.5,
  "type": "session.create",
  "data": { "capture": "app" }
}
```

Every payload object sets `additionalProperties: false` (matching `#[serde(deny_unknown_fields)]` in Rust).

## Binary Media Header (`>BdI`, 13 bytes)

Large binary payloads bypass JSON using a fixed 13-byte big-endian header:

| Offset | Field | Type | Description |
| --- | --- | --- | --- |
| `0` | `kind` | `u8` | `1` = `screen_frame` (JPEG), `2` = `audio_in` (LE PCM16 24 kHz mono), `3` = `voice_out` (LE PCM16 24 kHz mono), `4` = `video_chunk` (reserved for v1.0 H.264/HEVC/AV1) |
| `1..9` | `ts` | `f64` | Finite capture/record timestamp |
| `9..13` | `seq` | `u32` | Monotonic sequence number |

Maximum payload size is enforced at `16 MiB` (`MAX_MEDIA_PAYLOAD_LEN`).

## Modes, Capabilities & Errors

- **Modes:** `dry-run` (default), `background`, `drive`, `guide`
- **Capabilities:** `ax.query`, `ax.elements`, `live`, `voice.out`, `draw`, `draw.visible`, `routines`
- **Client errors:** `stale_target`, `no_frame_mapping`, `no_target_app`, `off_target_window`, `off_target_element`, `element_disabled`, `background_focus`, `bad_command`, `draw_limit`, `draw_secure_field`, `draw_paused`, `secure_field`, `ax_focus_failed`
- **`observed.via`:** `uia-invoke`, `uia-focus`, `uia-value`, `uia-toggle`, `uia-select`, `uia-expand`, `win-msg`, `sendinput`, `dry-run`, `noop`, `overlay`

## Verify Schema Sync

```powershell
cargo test --locked -p helldive-protocol --test schema_sync
```
