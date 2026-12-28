// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import type { Facts } from "../domain/facts";

const read = vi.hoisted(() => ({ data: {} as Facts }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: read.data }) }));
vi.mock("../api", () => ({ factsQuery: vi.fn(), confirmProbation: vi.fn(), isFieldConflict: () => false, patchFacts: vi.fn() }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({}) }));

let FactsCard: typeof import("./facts-card").FactsCard;
let FactsForm: typeof import("./facts-form").FactsForm;
beforeAll(async () => {
  await loadCatalog("ko");
  ({ FactsCard } = await import("./facts-card"));
  ({ FactsForm } = await import("./facts-form"));
});

function card(birth_date: string | null) {
  read.data = {
    employee_id: "person", hire_date: null, birth_date, work_email: null, id_type: null,
    employment: null, updated_at: "2026-10-21T00:00:00Z",
  };
  return renderToStaticMarkup(<FactsCard e={{ id: "person", name: "한기록" } as Parameters<typeof FactsCard>[0]["e"]} editing={false} onEdit={() => {}} />);
}

test("the employment record shows a recorded birth date's server mask and opens it only through the reveal", () => {
  const html = card("••••-••-••");
  expect(html).toContain("••••-••-••");
  expect(html).toContain(t("empCard.reveal.open", { field: t("facts.birthDate") }));
});

test("a missing birth date stays unregistered without a mask or reveal", () => {
  const html = card(null);
  expect(html).toContain(t("facts.notSet"));
  expect(html).not.toContain("••••-••-••");
  expect(html).not.toContain(t("empCard.reveal.open", { field: t("facts.birthDate") }));
});

test("a read-only record retains probation facts and offers no profile or probation writes", () => {
  card(null);
  read.data.employment = { employment_type: "REGULAR", probation_state: "OVERDUE", probation_end_date: "2026-10-23" } as Facts["employment"];
  const html = renderToStaticMarkup(<FactsCard e={{ id: "person", name: "한기록" } as Parameters<typeof FactsCard>[0]["e"]} readOnly editing={false} onEdit={() => {}} />);
  expect(html).toContain(t("facts.probation"));
  expect(html).not.toContain(t("facts.edit"));
  expect(html).not.toContain(t("facts.probation.confirm"));
});

test("FactsForm filters NOT_ISSUED out of ID_TYPE choices unless employeeStatus is PRE_HIRE", () => {
  card(null);
  const form = (employeeStatus: "ACTIVE" | "PRE_HIRE") => renderToStaticMarkup(
    <FactsForm f={read.data} name="Sample" employeeStatus={employeeStatus} refetch={() => {}} onClose={() => {}} />,
  );
  const activeHtml = form("ACTIVE");
  expect(activeHtml).toContain(t("enum.idType.DOMESTIC_RESIDENCE"));
  expect(activeHtml).not.toContain(t("enum.idType.NOT_ISSUED"));

  const preHireHtml = form("PRE_HIRE");
  expect(preHireHtml).toContain(t("enum.idType.NOT_ISSUED"));
});

test("a pay the reader may not see is said on the card and is no field of the form", () => {
  card(null);
  read.data.employment = { employment_type: "REGULAR", probation_state: "NONE", base_pay_won: null, pay_unit: null, pay_withheld: true } as Facts["employment"];
  const person = { id: "person", name: "Sample" } as Parameters<typeof FactsCard>[0]["e"];
  const html = renderToStaticMarkup(<FactsCard e={person} editing={false} onEdit={() => {}} />);
  expect(html).toContain(t("facts.pay.withheld"));
  const form = renderToStaticMarkup(<FactsForm f={read.data} name="Sample" employeeStatus="ACTIVE" refetch={() => {}} onClose={() => {}} />);
  expect(form).toContain(t("facts.pay.withheld"));
  expect(form).not.toContain(t("facts.payUnit"));
});
