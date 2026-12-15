// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { LifecycleWhy } from "./lifecycle-what";
import { EMPTY } from "./use-lifecycle-draft";

vi.mock("@tanstack/react-query", async (original) => ({
  ...await original<typeof import("@tanstack/react-query")>(),
  useQuery: () => ({ data: { domain: "lifecycle_transfer", items: [{ code: "REORG", label: "Reorganisation", active: true, requires_note: false }] }, isPending: false }),
}));

beforeAll(() => loadCatalog("ko"));
const why = (setup: boolean, demotion = false, replaces = false) => renderToStaticMarkup(
  <LifecycleWhy kind={demotion ? "PROMOTE" : "TRANSFER"} v={EMPTY} set={() => {}} demotion={demotion} replaces={replaces} correcting={false} voidNote={false} show={() => false} setup={setup} />,
);

test("fixing a department during setup asks no reason code and no note", () => {
  const html = why(true);
  expect(html).not.toContain(t("lifecycle.reasonCode"));
  expect(html).not.toContain(t("lifecycle.reason.note"));
});

test("after go-live a transfer still asks its reason", () => {
  const html = why(false);
  expect(html).toContain(t("lifecycle.reasonCode"));
  expect(html).toContain(t("lifecycle.reason.note"));
});

test("a demotion during setup keeps its code and note: the server still asks them", () => {
  const html = why(true, true);
  expect(html).toContain(t("lifecycle.reasonCode"));
  expect(html).toContain(t("lifecycle.reason.note"));
});

test("replacing a scheduled change asks why the first one goes only after go-live", () => {
  expect(why(true, false, true)).not.toContain(t("lifecycle.replace.reason"));
  expect(why(false, false, true)).toContain(t("lifecycle.replace.reason"));
});
