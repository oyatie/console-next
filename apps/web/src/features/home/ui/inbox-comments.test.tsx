// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { i18n, loadCatalog, t } from "@console/i18n";
import type { InboxCommentsPage } from "../api";
import { InboxComments } from "./inbox-comments";

const state = vi.hoisted(() => ({
  data: { items: [] } as InboxCommentsPage,
}));

vi.mock("@tanstack/react-query", () => ({
  useQuery: () => ({ data: state.data, isSuccess: true, isPending: false, isError: false }),
}));

vi.mock("../../../lib/react/command", () => ({
  useCommand: () => ({ mutate: vi.fn(), isPending: false, error: null }),
}));

beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
});

test("renders empty state and composer when an inbox item has no comments", () => {
  state.data = { items: [] };
  const html = renderToStaticMarkup(<InboxComments id="item-1" />);
  expect(html).toContain(t("home.inbox.comments.title"));
  expect(html).toContain(t("home.inbox.comments.empty"));
  expect(html).toContain(t("home.inbox.comments.submit"));
});

test("renders append-only comments with author name and message body", () => {
  state.data = {
    items: [
      {
        id: "c-1",
        item_id: "item-1",
        author_id: "u-1",
        author_name: "Minho Lee",
        body: "Verified effective date with payroll lead",
        created_at: "2026-11-10T03:00:00Z",
      },
    ],
  };
  const html = renderToStaticMarkup(<InboxComments id="item-1" />);
  expect(html).toContain("Minho Lee");
  expect(html).toContain("Verified effective date with payroll lead");
  expect(html).not.toContain(t("home.inbox.comments.empty"));
});
