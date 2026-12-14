// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { session } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { ConsoleLiveNotices } from "./console-live-notices";

const notices = vi.hoisted(() => ({ outage: null, retrying: false, stale: true, lastEventAt: 1 }));
vi.mock("../../features/health/api/active-status", () => ({
  healthStatus: { get: () => notices, subscribe: () => () => {}, mount: () => () => {}, retry: async () => {} },
  pickLocalized: (value: string) => value,
  STATUS_PAGE_URL: "https://status.example",
}));

beforeAll(() => loadCatalog("ko"));
afterEach(() => session.set(null));

const signIn = () => session.set({ access_token: `h.${btoa(JSON.stringify({ sub: "u", org: "o" }))}.s`, token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false });

test("a stream cut off by an ended session draws no staleness notice over the screen kept for re-auth", () => {
  signIn();
  expect(renderToStaticMarkup(<ConsoleLiveNotices active />)).toContain(t("live.noticesLabel"));
  session.expire("session_idle_expired");
  expect(session.lost).toBe(true);
  expect(renderToStaticMarkup(<ConsoleLiveNotices active />)).toBe("");
});
