// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { NoWork } from "./no-work";

const link = vi.hoisted(() => ({ linked: false }));
vi.mock("../../../reference/person/ui/use-employee-link", () => ({ useEmployeeLink: () => link }));
beforeAll(() => loadCatalog("ko"));

const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
const html = (linked: boolean, rows: number) => {
  link.linked = linked;
  return renderToStaticMarkup(<RouterContextProvider router={router}><NoWork rows={rows} /></RouterContextProvider>);
};
const pages = (markup: string) => [...markup.matchAll(/href="([^"]+)"/g)].map(match => match[1]);

test("an employee finds their own pages, and no claim of an empty list beside a task", () => {
  const own = ["/payslips", "/leave", "/me/attendance", "/account"];
  const empty = html(true, 0);
  expect(empty).toContain(t("home.noWork.title"));
  expect(empty).not.toContain(t("home.noWork.reason"));
  expect(pages(empty)).toEqual(own);
  const beside = html(true, 1);
  expect(beside).not.toContain(t("home.noWork.title"));
  expect(pages(beside)).toEqual(own);
});

test("an account linked to nobody is told why it is empty, and nothing beside a task", () => {
  const empty = html(false, 0);
  expect(empty).toContain(t("home.noWork.reason"));
  expect(pages(empty)).toEqual(["/account"]);
  expect(html(false, 1)).toBe("");
});
