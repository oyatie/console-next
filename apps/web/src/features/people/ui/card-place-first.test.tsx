// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { ReactNode } from "react";
import { loadCatalog, t } from "@console/i18n";
import type { MenuEntry } from "../../../ui/menu/menu-button";
import { CardHead } from "./card-head";
import type { Card } from "./use-card";

vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { items: [] } }) }));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <span>{children}</span>, useNavigate: () => vi.fn() }));
vi.mock("../../../lib/release-toggles", () => ({ useReleaseToggle: () => false }));
vi.mock("./use-case-actions", () => ({ useOwnRecord: () => false }));
vi.mock("../../../reference/payroll/ui/employee-pay-link", () => ({ EmployeePayLink: () => null }));
vi.mock("./end-actions", () => ({ EndActions: () => null }));
vi.mock("./employee-warnings", () => ({ EmployeeWarnings: () => null }));
vi.mock("./exit-block", () => ({ ExitCases: () => null }));
vi.mock("../../../ui/menu/menu-button", () => ({ MenuButton: ({ label, items }: { label: string; items: MenuEntry[] }) => <menu aria-label={label}>{items.map((i) => i.id).join(" ")}</menu> }));
beforeAll(() => loadCatalog("ko"));

const offered = (employee: object, allowed: string[]) => {
  const e = { id: "employee", name: "Synthetic Person", status: "ACTIVE", ...employee };
  const allowed_events = allowed.map((event_type) => ({ event_type, required_signoffs: [] }));
  const c = {
    e, editable: true, d: { employee: e, allowed_events, allowed_scheduled_events: [] },
    personal: {}, events: { isSuccess: true, data: { items: [] } }, corrections: { data: { items: [] } },
    place: { entity: "Synthetic Co", path: [] }, title: () => undefined,
  } as unknown as Card;
  const html = renderToStaticMarkup(<CardHead c={c} onTab={() => {}} onAct={() => {}} onGo={() => {}} onKeys={() => {}} />);
  return html.split(`<menu aria-label="${t("empCard.verb.act")}">`)[1]?.split("</menu>")[0]?.split(" ") ?? [];
};

test("somebody without a legal entity is offered their placement first, where they may be transferred", () => {
  expect(offered({}, ["TRANSFER"])[0]).toBe("unplaced");
  expect(offered({}, [])).not.toContain("unplaced");
  expect(offered({ legal_entity_id: "entity" }, ["TRANSFER"])).toContain("TRANSFER");
  expect(offered({ legal_entity_id: "entity" }, ["TRANSFER"])).not.toContain("unplaced");
});
