import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { resolve } from "node:path";

const DESKTOP_ROOT = resolve(import.meta.dirname, "..");

test("tauri.conf.json enforces strict CSP, msi+nsis bundles, and HTTPS-only updater pubkey", () => {
  const conf = JSON.parse(
    readFileSync(resolve(DESKTOP_ROOT, "src-tauri/tauri.conf.json"), "utf8"),
  );
  const csp = conf.app?.security?.csp ?? "";
  assert.match(csp, /default-src 'self'/);
  assert.doesNotMatch(csp, /unsafe-eval/);

  assert.ok(conf.bundle?.targets?.includes("msi"));
  assert.ok(conf.bundle?.targets?.includes("nsis"));

  const updater = conf.plugins?.updater;
  assert.ok(updater?.pubkey?.length > 40);
  assert.ok(!updater.pubkey.startsWith("RWR"));
  assert.ok(updater?.endpoints?.length >= 1);
  for (const url of updater.endpoints) {
    assert.ok(url.startsWith("https://"), `updater endpoint must be HTTPS: ${url}`);
  }
});

test("overlay and confirm capabilities remain least-privilege (no updater)", () => {
  for (const name of ["overlay.json", "confirm.json", "popover.json", "onboarding.json"]) {
    const cap = JSON.parse(
      readFileSync(resolve(DESKTOP_ROOT, `src-tauri/capabilities/${name}`), "utf8"),
    );
    assert.ok(
      !(cap.permissions ?? []).includes("updater:default"),
      `${name} must not grant updater:default`,
    );
  }
  const settingsCap = JSON.parse(
    readFileSync(resolve(DESKTOP_ROOT, "src-tauri/capabilities/settings.json"), "utf8"),
  );
  assert.ok((settingsCap.permissions ?? []).includes("updater:default"));
});

test("local provider defaults omit /v1 suffix and draw limits match core constants", () => {
  const ipc = readFileSync(resolve(DESKTOP_ROOT, "src/shared/ipc.ts"), "utf8");
  assert.match(ipc, /ollamaUrl:\s*"http:\/\/127\.0\.0\.1:11434"/);
  assert.match(ipc, /lmstudioUrl:\s*"http:\/\/127\.0\.0\.1:1234"/);
  assert.match(ipc, /vllmUrl:\s*"http:\/\/127\.0\.0\.1:8000"/);

  const limits = readFileSync(resolve(DESKTOP_ROOT, "src/overlay/drawLimits.ts"), "utf8");
  assert.match(limits, /maxOverlayDraws:\s*24/);
  assert.match(limits, /maxOverlayKept:\s*8/);
  assert.match(limits, /maxStrokePoints:\s*40/);
});
