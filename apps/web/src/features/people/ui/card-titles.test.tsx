// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { ReactNode } from "react";
import { loadCatalog } from "@console/i18n";
import { CardHead } from "./card-head";
import { CardSpine } from "./card-spine";
import type { Card } from "./use-card";

vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { items: [] } }) }));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <span>{children}</span>, useNavigate: () => vi.fn() }));
vi.mock("../../../lib/release-toggles", () => ({ useReleaseToggle: () => false }));
vi.mock("./use-case-actions", () => ({ useOwnRecord: () => false }));
vi.mock("../../../reference/payroll/ui/employee-pay-link", () => ({ EmployeePayLink: () => null }));
vi.mock("./end-actions", () => ({ EndActions: () => null }));
vi.mock("./employee-warnings", () => ({ EmployeeWarnings: () => null }));
vi.mock("./exit-block", () => ({ ExitCases: () => null }));
beforeAll(() => loadCatalog("ko"));

// A person with a catalog grade and a title: the grade's catalog entry is what the old reads put in the title's place.
const card = (labels: object): Card => {
  const e = { id: "employee", name: "Synthetic Person", status: "ACTIVE", position: "Staff", ...labels };
  return {
  e,
  d: { employee: e, classification: { grade_id: "grade" }, allowed_events: [], allowed_scheduled_events: [] },
  personal: {}, events: { isSuccess: true, data: { items: [] } }, corrections: { data: { items: [] } },
  place: { entity: "Synthetic Co", path: [] }, title: (id?: string | null) => (id === "grade" ? "G3" : undefined),
  } as unknown as Card;
};

test("the card head's facts read the title, position kind and grade each from its own label", () => {
  const html = renderToStaticMarkup(<CardHead c={card({ job_title_label: "Manager", position_kind_label: "Team Lead", grade_label: "G3" })} onTab={() => {}} onAct={() => {}} onGo={() => {}} onKeys={() => {}} />);
  expect(html).toContain("Manager · Team Lead · G3");
  const graded = renderToStaticMarkup(<CardHead c={card({ grade_label: "G3" })} onTab={() => {}} onAct={() => {}} onGo={() => {}} onKeys={() => {}} />);
  // The grade alone is shown as the grade, and the untitled free text is not shown as a title.
  expect(graded).toContain("G3");
  expect(graded).not.toContain("Staff");
});

test("the card spine's present line reads the title, position kind and grade each from its own label", () => {
  const html = renderToStaticMarkup(<CardSpine c={card({ job_title_label: "Manager", position_kind_label: "Team Lead", grade_label: "G3" })} onAct={() => {}} onLedger={() => {}} onHistory={() => {}} />);
  expect(html).toContain("Manager · Team Lead · G3");
  expect(html).not.toContain("Staff");
});
