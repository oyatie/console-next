// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { session } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { ConsoleLiveNotices } from "./console-live-notices";

const notices = vi.hoisted(() => ({ outage: null, retrying: false, stale: true, lastEventAt: 1, unverified: false }));
vi.mock("../../features/health/api/active-status", () => ({
  healthStatus: { get: () => notices, subscribe: () => () => {}, mount: () => () => {}, retry: async () => {} },
  pickLocalized: (value: string) => value,
  STATUS_PAGE_URL: "https://status.example",
}));

const line = vi.hoisted(() => ({ online: true, missing: false }));
vi.mock("../../lib/chunk-guard", async original => ({ ...await original<typeof import("../../lib/chunk-guard")>(), partMissing: { get: () => line.missing, subscribe: () => () => {} } }));
vi.mock("../../lib/react/use-online", () => ({ useOnline: () => line.online }));
vi.mock("../../lib/react/held-navigation", () => ({ useHeldNavigation: () => false }));

beforeAll(() => loadCatalog("ko"));
afterEach(() => { session.set(null); line.online = true; line.missing = false; });

const signIn = () => session.set({ access_token: `h.${btoa(JSON.stringify({ sub: "u", org: "o" }))}.s`, token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false });

test("a stream cut off by an ended session draws no staleness notice over the screen kept for re-auth", () => {
  signIn();
  expect(renderToStaticMarkup(<ConsoleLiveNotices active />)).toContain(t("live.noticesLabel"));
  session.expire("session_idle_expired");
  expect(session.lost).toBe(true);
  expect(renderToStaticMarkup(<ConsoleLiveNotices active />)).toBe("");
});

test("without a line the window has one strip: what goes on when it is back", async () => {
  signIn();
  line.online = false;
  renderToStaticMarkup(<ConsoleLiveNotices active />);
  await import("../../ui/live/staleness-bar");
  await new Promise(resolve => setTimeout(resolve, 0));
  const idle = renderToStaticMarkup(<ConsoleLiveNotices active />);
  expect(idle.match(/role="status"/g)).toHaveLength(1);
  expect(idle).toContain(t("common.read.offline"));
  expect(idle).not.toContain(t("live.status.stale"));
  expect(renderToStaticMarkup(<ConsoleLiveNotices active opening />)).toContain(t("live.status.opening"));
});

test("a part that cannot be loaded any more is said once the line is there, with the press that reloads", async () => {
  signIn();
  Object.assign(line, { online: false, missing: true });
  renderToStaticMarkup(<ConsoleLiveNotices active />);
  await import("../../ui/live/staleness-bar");
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(renderToStaticMarkup(<ConsoleLiveNotices active />)).not.toContain(t("live.status.missing"));
  line.online = true;
  const said = renderToStaticMarkup(<ConsoleLiveNotices active />);
  expect(said.match(/role="status"/g)).toHaveLength(1);
  expect(said).toContain(t("live.status.missing"));
  expect(said).toContain(t("common.crashed.action"));
  expect(said).not.toContain(t("live.status.stale"));
});

test("a staleness notice offers the status page only when the last public read could not verify service health", async () => {
  signIn();
  const draw = async (unverified: boolean) => {
    Object.assign(notices, { unverified });
    renderToStaticMarkup(<ConsoleLiveNotices active />);
    await import("../../ui/live/staleness-bar");
    await new Promise(resolve => setTimeout(resolve, 0));
    return renderToStaticMarkup(<ConsoleLiveNotices active />);
  };
  const link = t("live.statusPage");
  const verified = await draw(false);
  expect(verified).toContain('role="status"');
  expect(verified).not.toContain(link);
  const unverified = await draw(true);
  expect(unverified).toContain(link);
  expect(unverified).toContain('href="https://status.example"');
  Object.assign(notices, { unverified: false });
});
