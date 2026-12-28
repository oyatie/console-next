import { defineConfig } from "vitest/config";
import { EqualTimeParts } from "./scripts/web-test-parts.mjs";
// Browser-backed tests (Playwright in Vitest) run several real waits per test; 5 s timed out on loaded CI runners.
// A browser-backed file keeps about two cores busy (its worker with an in-process Vite server, plus Chromium), so the
// default, one worker per core less one, starved every test: on 4 cores, 2 workers finished sooner than 3 on half the CPU.
export default defineConfig({ cacheDir: ".cache/vitest", test: { sequence: { sequencer: EqualTimeParts }, testTimeout: 15_000, maxWorkers: "50%", include: ["apps/*/src/**/*.test.{ts,tsx}", "packages/*/src/**/*.test.{ts,tsx}", "scripts/*.test.ts", "e2e/perf/*.test.ts", "e2e/persona/*.test.ts", "e2e/mock/**/*.test.ts"] } });
