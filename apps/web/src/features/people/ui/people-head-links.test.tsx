// SPDX-License-Identifier: LicenseRef-Proprietary
import { isValidElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ListRecordProps } from "../../../ui/patterns/list-record-contract";
import { AppointmentsContent } from "./appointments-content";
import { NoticeListPage } from "./notice-list-page";

type Search = Record<string, unknown>;
vi.mock("@tanstack/react-router", () => ({
  // The router link, drawn with where it goes and the search it would navigate to from the appointments tab.
  Link: ({ children, to, search, className }: { children: ReactNode; to: string; search?: Search | ((prev: Search) => Search); className?: string }) => (
    <span data-to={to} data-search={JSON.stringify(typeof search === "function" ? search({ tab: "appointments" }) : search)} className={className}>{children}</span>
  ),
  getRouteApi: () => ({ useSearch: () => ({}), useNavigate: () => vi.fn(), useRouteContext: () => ({ peopleAccess: { appointments: { domain: "hr_basic", level: "edit" } } }) }),
  useNavigate: () => vi.fn(),
}));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ isSuccess: true, isPending: false, error: null, data: { is_ops: true, items: [], capabilities: [{ feature: "employee_directory_manage", permission: "allow", org_wide: true }] } }) }));
// A static render reads the Classic look by default; these heads are the Console look's.
vi.mock("../../../experience/dom", async original => ({ ...await original<object>(), useActiveExperienceId: () => "console" }));
const heads = vi.hoisted(() => [] as ListRecordProps["head"][]);
vi.mock("../../../ui/patterns/list-record", () => ({ ListRecord: ({ head }: ListRecordProps) => (heads.push(head), null) }));

beforeAll(() => loadCatalog("ko"));

/** The page head's one primary action, drawn: a primary that goes somewhere is a link. */
function primaryOf(page: ReactNode) {
  heads.length = 0;
  renderToStaticMarkup(page);
  const primary = heads.at(-1)?.primary;
  return isValidElement(primary) ? renderToStaticMarkup(primary) : JSON.stringify(primary);
}

test("the notices list opens its composer through a link", () => {
  const html = primaryOf(<NoticeListPage />);
  expect(html).toMatch(new RegExp(`^<span data-to="/people/notices/new"[^>]*class="[^"]*btn--primary[^"]*">${t("notice.new.title")}</span>$`));
});

test("the appointments tab opens the paste sheet through a link that keeps the tab", () => {
  const html = primaryOf(<AppointmentsContent />);
  const search = JSON.stringify({ tab: "appointments", bulk: "paste" }).replaceAll('"', "&quot;");
  expect(html).toMatch(new RegExp(`^<span data-to="/people" data-search="${search}"[^>]*class="[^"]*btn--primary[^"]*">${t("bulk.openPaste")}</span>$`));
});
