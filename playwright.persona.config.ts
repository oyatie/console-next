// SPDX-License-Identifier: LicenseRef-Proprietary
import { defineConfig } from "@playwright/test";
import config from "./playwright.config";

// The persona audit (e2e/persona): one synthetic group of about 1,000 people shared by every spec, built once per
// database and kept in the slot's cache. One worker: the personas' passkeys carry signature counters that two workers
// would race, and the journeys time screens, which a second worker's load would distort.
export default defineConfig({
  ...config,
  forbidOnly: !!process.env.CI,
  testIgnore: [],
  testMatch: ["**/persona/*.spec.ts"],
  workers: 1,
  fullyParallel: false,
  timeout: 600_000,
  projects: [{ name: "persona" }],
});
