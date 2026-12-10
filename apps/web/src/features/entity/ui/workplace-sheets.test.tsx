// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { Node, Place } from "../../../reference/org/domain/structure";
import { WorkplaceSheet } from "./workplace-sheets";

const queryState = vi.hoisted(() => ({
  current: { isPending: true, isFetching: true, isError: false, data: undefined as { delete: { allowed: boolean } } | undefined, error: null as unknown, refetch: vi.fn() },
}));

vi.mock("@tanstack/react-query", () => ({
  useQuery: () => queryState.current,
}));
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: ({ title, children }: { title: string; children: ReactNode }) => <section data-sheet-title={title}>{children}</section>,
}));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  queryState.current = { isPending: true, isFetching: true, isError: false, data: undefined, error: null, refetch: vi.fn() };
});

const node: Node = { id: "wp-1", kind: "WORKPLACE", name: "HQ Site", children: [], headcount: 10, direct_headcount: 10, dispatched_headcount: 0, chips: [] };
const place: Place = { node, parent: node, entity: { ...node, kind: "LEGAL_ENTITY" }, workplace: node, path: [] };

test("workplace close sheet renders loading state via ReadInSheet instead of null", () => {
  const html = renderToStaticMarkup(
    <WorkplaceSheet act="wp-close" at={{ kind: "workplace", ...place }} setup={false} onClose={() => undefined} onSelect={() => undefined} onAct={() => undefined} />,
  );
  expect(html).toContain(`data-sheet-title="${t("workplace.close.title", { name: node.name })}"`);
  expect(html).toContain('aria-busy="true"');
  expect(html).not.toContain('role="alert"');
});

test("workplace delete sheet renders error state inside ReadInSheet on read failure", () => {
  queryState.current = { isPending: false, isFetching: false, isError: true, data: undefined, error: new Error("read failed"), refetch: vi.fn() };
  const html = renderToStaticMarkup(
    <WorkplaceSheet act="wp-delete" at={{ kind: "workplace", ...place }} setup={false} onClose={() => undefined} onSelect={() => undefined} onAct={() => undefined} />,
  );
  expect(html).toContain(`data-sheet-title="${t("orgStructure.wp.deleteTitle", { name: node.name })}"`);
  expect(html).toContain('role="alert"');
  expect(html).toContain(t("common.loadFailed.title"));
});
