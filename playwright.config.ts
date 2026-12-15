import path from "node:path";
import { defineConfig } from "@playwright/test";
import { e2eBrowser } from "./e2e/browser";
import { LIFECYCLE_TODAY_FILE } from "./e2e/clock";
import { AGENT, CACHE_DIR, COMPOSE_PROJECT, OUTPUT_DIR, PORTS } from "./e2e/slot";

// Runs against the real backend from an EMPTY database (no fixtures): every row is created
// through the UI. WebAuthn RP id is `localhost`, so the app is always addressed as localhost.
//
// E2E_SERVED=1 is the production shape: the Rust backend serves the built SPA itself
// (CONSOLE_WEB_DIST) on one origin; otherwise Vite serves the app and proxies /api.
const served = process.env.E2E_SERVED === "1";
// E2E_REUSE=1 reuses a dev/visual stack; served release proofs always start with an empty database.
const reuse = process.env.E2E_REUSE === "1" && !served;
// Docker teardown needs the same daemon budget as startup, including on a loaded shared host.
const stackTimeout = 300_000;
const browserName = e2eBrowser();
const xbrowser = browserName !== "chromium";
const perfTag = /(?:^|\s)@perf(?=\s|$)/;
const ordinaryOnly = process.env.E2E_PERF === "1" ? /@clock/ : [/@clock/, perfTag];
const origin = served ? `http://localhost:${PORTS.backend}` : `http://localhost:${PORTS.web}`;
const backendEnv = {
  CONSOLE_APP_BIN: process.env.CONSOLE_APP_BIN ?? "backend/target/debug/console-app",
  CONSOLE_WEB_ORIGIN: origin,
  // The slot's own stack (e2e/slot.ts): ports, compose project and cache never overlap another slot's.
  CONSOLE_DEV_PROJECT: COMPOSE_PROJECT,
  CONSOLE_DEV_PG_PORT: String(PORTS.pg),
  CONSOLE_DEV_S3_PORT: String(PORTS.s3),
  CONSOLE_DEV_OTEL_PORT: String(PORTS.otel),
  CONSOLE_DEV_BACKEND_PORT: String(PORTS.backend),
  CONSOLE_MAILPIT_SMTP_PORT: String(PORTS.smtp),
  CONSOLE_MAILPIT_UI_PORT: String(PORTS.mailUi),
  E2E_CACHE_DIR: CACHE_DIR,
  // The dev/test switch for applying scheduled actions on a date a test chooses (see e2e/clock.ts).
  CONSOLE_DEV_LIFECYCLE_TODAY_FILE: LIFECYCLE_TODAY_FILE,
  // The production trusted-proxy path: the backend honours X-Forwarded-For from its one local hop (Vite's
  // proxy, or the browser on localhost), so each test context has its own client IP (e2e/flows.ts newContext).
  CONSOLE_TRUSTED_PROXY_COUNT: "1",
  CONSOLE_TRUSTED_PROXY_CIDRS: "127.0.0.1/32,::1/128",
  // The run's throwaway database commits without waiting on the VM's disk (scripts/backend-dev.mjs).
  CONSOLE_DEV_ASYNC_COMMIT: "1",
  CONSOLE_EMAIL_STUB_MODE: "e2e",
  CONSOLE_RELEASE_TOGGLES: "approvals,hr-custom-fields,hr-corrections,hr-bulk-history,setup-step-owners,org-unit-reactivate,entity-scope-switcher,attendance-punch-import,attendance-declared-hours,org-head-appointments,approval-policies-ui,approvals-return-bulk-print,org-chrome,notification-center",
  // Paired release proofs may serve the shipped FE build while using this branch's test harness.
  ...(served
    ? { CONSOLE_WEB_DIST: path.resolve(process.env.CONSOLE_WEB_DIST ?? "apps/web/dist") }
    : {}),
};

export default defineConfig({
  testDir: "e2e",
  outputDir: OUTPUT_DIR,
  globalSetup: "./e2e/global-setup.ts",
  forbidOnly: !!process.env.CI,
  timeout: 120_000,
  expect: { timeout: process.env.E2E_PERF === "1" ? 30_000 : 5_000 },
  // Every test builds its own tenant through the product, so tests run side by side (one backend, one Vite).
  fullyParallel: true,
  grepInvert: process.env.E2E_PERF === "1" ? undefined : perfTag,
  // Separate profiles own short-TTL sessions and backend-free screen state proofs.
  testIgnore: [/live-renew\.server-expiry\.spec\.ts$/, /\/(coldstart|mock|ops|states)\//, /\/layout\/layout\.spec\.ts$/, /\/perf\/.*\.test\.ts$/, ...(xbrowser ? [/visual\.spec\.ts/] : [])],
  workers: Number(process.env.E2E_WORKERS ?? (process.env.CI ? 2 : 4)),
  // Every run records its passing tests' durations, which scripts/e2e-slot.mjs plans shards from. A sharded
  // e2e:agent run passes the caller's --reporter as E2E_REPORTER and collects one blob per job to merge.
  reporter: [
    ...(process.env.E2E_REPORTER ?? (process.env.CI ? "dot" : "list")).split(",").map((name) => [name] as const),
    ["./e2e/timings-reporter.mjs"],
    ...(process.env.PLAYWRIGHT_BLOB_OUTPUT_FILE ? [["blob"] as const] : []),
  ],
  // One engine per run: fixed tenant identifiers cannot share one database across engines.
  // The clock specs and the gallery baselines stay Chromium-only.
  projects: xbrowser
    ? [{ name: browserName, grepInvert: ordinaryOnly }]
    : [
        { name: "parallel", grepInvert: ordinaryOnly },
        // Date-moving tests (e2e/clock.ts) share the backend's one apply date: alone, one at a time, after the rest.
        { name: "clock", grep: /@clock/, workers: 1, dependencies: ["parallel"] },
      ],
  // Both projects share the visual baselines (no project name in the file name).
  snapshotPathTemplate: "{snapshotDir}/{testFileDir}/{testFileName}-snapshots/{arg}{-snapshotSuffix}{ext}",
  // CI: one retry, but a test that passes only on retry still fails the run, except where the live browser suite names it
  // as flaky instead (shortcut: E2E_FLAKY_NAMED lets the release go out while flaky tests are fixed; it goes once the list is empty).
  retries: process.env.CI ? 1 : 0,
  failOnFlakyTests: !!process.env.CI && process.env.E2E_FLAKY_NAMED !== "1",
  use: {
    browserName,
    baseURL: origin,
    locale: "ko-KR",
    timezoneId: "Asia/Seoul",
    // CI keeps the first failing run's trace: a test that passes on its retry leaves the only record of the failure.
    trace: process.env.E2E_PERF === "1" ? "off" : { mode: process.env.CI ? "retain-on-first-failure" : "retain-on-failure", screenshots: false },
  },
  webServer: [
    {
      // E2E_PREBUILT=1: a sharded run built apps/web/dist once, so its jobs do not build into it side by side.
      command: served
        ? `${process.env.E2E_PREBUILT === "1" ? "" : "npm run build && "}node scripts/backend-dev.mjs --reset`
        : `node scripts/backend-dev.mjs${reuse ? "" : " --reset"}`,
      // Start the launcher before probing a port that may belong to a dead run.
      ...(reuse ? { url: `http://127.0.0.1:${PORTS.backend}/readyz` } : { wait: { stdout: /\[backend\] ready/ } }),
      gracefulShutdown: { signal: "SIGTERM", timeout: stackTimeout },
      timeout: stackTimeout,
      reuseExistingServer: reuse,
      env: backendEnv,
      // E2E_BACKEND_LOG=1: the backend's log (RUST_LOG, default info) in this run's output, as [WebServer] lines.
      stdout: process.env.E2E_BACKEND_LOG === "1" ? "pipe" : "ignore",
    },
    ...(served
      ? []
      : [{ command: "node scripts/e2e-web.mjs", url: origin, gracefulShutdown: { signal: "SIGTERM" as const, timeout: 5_000 }, reuseExistingServer: !AGENT, env: { CONSOLE_WEB_PORT: String(PORTS.web), CONSOLE_BACKEND: `http://127.0.0.1:${PORTS.backend}` } }]),
  ],
});
