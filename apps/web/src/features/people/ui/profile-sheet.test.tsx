// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { EMPLOYMENT_TYPE, label } from "../../../lib/labels";
import { ProfileSheet } from "./profile-sheet";

vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<typeof import("@tanstack/react-router")>()),
  useNavigate: () => () => undefined,
  Link: ({ children }: { children: ReactNode }) => <span>{children}</span>,
}));
vi.mock("../../../ui/composer/composer", () => ({ Composer: ({ children }: { children: ReactNode }) => <div>{children}</div> }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, isError: false, error: null, mutate: () => undefined, reset: () => undefined }) }));
beforeAll(() => loadCatalog("en"));

test("a person with no employment type is given one here, not sent back to the roster import", () => {
  const d = { employee: { id: "emp-1", name: "Uma Kept", hire_date: "2026-01-02" }, employment: null, pending_employment: null } as unknown as components["schemas"]["EmployeeDetail"];
  const html = renderToStaticMarkup(<ProfileSheet d={d} mode="correct" onClose={() => undefined} onDone={() => undefined} />);
  expect(html).toContain(label(EMPLOYMENT_TYPE, "REGULAR"));
  expect(html, "pay is kept on the employment record the type makes").not.toContain(t("profile.field.base_pay"));
});

test("the correction names a phone kept on the person, without an employment profile, as the current phone", () => {
  const d = {
    employee: { id: "emp-1", name: "Uma Kept", employee_number: "E-1", hire_date: "2026-01-02" },
    employment: null,
    pending_employment: null,
    phone_e164: "010-••••-5678",
  } as unknown as components["schemas"]["EmployeeDetail"];
  const html = renderToStaticMarkup(<ProfileSheet d={d} mode="correct" onClose={() => undefined} onDone={() => undefined} />);
  expect(html).toContain(t("profile.current", { value: "010-••••-5678" }));
});

test("a reader without the payroll right corrects the phone and is told whose right the pay needs", () => {
  const d = {
    employee: { id: "emp-1", name: "Uma Kept", hire_date: "2026-01-02" }, pending_employment: null,
    employment: { employment_type: "REGULAR", phone_e164: "010-••••-5678", pay_withheld: true },
  } as unknown as components["schemas"]["EmployeeDetail"];
  const html = renderToStaticMarkup(<ProfileSheet d={d} mode="correct" onClose={() => undefined} onDone={() => undefined} />);
  expect(html).toContain(t("profile.current", { value: "010-••••-5678" }));
  expect(html).toContain(t("facts.pay.withheld"));
  expect(html).not.toContain(t("profile.won"));
});
