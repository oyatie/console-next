// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { i18n, loadCatalog, t } from "@console/i18n";
import type { InboxCommentsPage } from "../api";
import { postItemComment } from "../api";
import { InboxComments } from "./inbox-comments";

const state = vi.hoisted(() => ({
  data: { items: [] } as InboxCommentsPage,
  post: vi.fn(async () => ({ data: { id: "c-new" }, response: new Response(null, { status: 201 }) })),
  runs: [] as Array<(input: string, key: string) => Promise<unknown>>,
}));

vi.mock("@console/api", async original => {
  const mod = await original<typeof import("@console/api")>();
  return {
    ...mod,
    api: { ...mod.api, POST: state.post },
  };
});

vi.mock("@tanstack/react-query", () => ({
  useQuery: () => ({ data: state.data, isSuccess: true, isPending: false, isError: false }),
}));

vi.mock("../../../lib/react/command", () => ({
  useCommand: (opts: { run: (input: string, key: string) => Promise<unknown> }) => {
    state.runs.push(opts.run);
    return { mutate: vi.fn(), isPending: false, error: null };
  },
}));

beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
});

beforeEach(() => {
  state.post.mockClear();
  state.runs = [];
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

test("postItemComment forwards Idempotency-Key from useCommand", async () => {
  await postItemComment("item-42", "Checked", "idem-key-123");
  expect(state.post).toHaveBeenCalledWith("/api/v1/me/action-inbox/items/{id}/comments", {
    params: { path: { id: "item-42" }, header: { "Idempotency-Key": "idem-key-123" } },
    body: { body: "Checked" },
  });

  state.post.mockClear();
  renderToStaticMarkup(<InboxComments id="item-99" />);
  await state.runs[0]!("Follow-up note", "cmd-key-456");
  expect(state.post).toHaveBeenCalledWith("/api/v1/me/action-inbox/items/{id}/comments", {
    params: { path: { id: "item-99" }, header: { "Idempotency-Key": "cmd-key-456" } },
    body: { body: "Follow-up note" },
  });
});
