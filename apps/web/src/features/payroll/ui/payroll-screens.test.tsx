// SPDX-License-Identifier: LicenseRef-Proprietary
// Payroll screens rendered from stated server answers: the pay group assign button, provisional reference rates and
// the payslip delivery pane.
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { rate } from "../../../../../../e2e/mock/payroll";
import { commitLabel } from "../../../ui/composer/actions";
import type { PayrollRate } from "../api";
import type { PayrollRunDetail } from "../domain/run-register";
import { fmtWon, issuedReceipt, unpaidByBankFile } from "../present";
import { PayGroupMembersPage } from "./pay-group-members-page";
import { PayrollReferenceConsole } from "./reference-console";
import { ReferenceRegister } from "./reference-register";
import { RunLifecyclePane } from "./run-lifecycle-pane";

const reads = vi.hoisted(() => new Map<string, unknown>());
vi.mock("@tanstack/react-query", async (original) => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQuery: (await import("../../../lib/read-test-helpers")).answerReads(reads),
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, search }: { children: unknown; search?: object }) => <span data-search={JSON.stringify(search)}>{children as never}</span>,
  useNavigate: () => () => {},
  useSearch: () => ({ entity: "ent-1" }),
  useRouter: () => undefined,
}));

beforeAll(() => loadCatalog("en"));
afterEach(() => reads.clear());

test("the assign button says why it cannot be pressed before a group and date are chosen", () => {
  reads.set("/api/v1/payroll/pay-groups", {
    legal_entities: [{ id: "ent-1", name: "Entity A" }],
    items: [{ id: "g-1", legal_entity_id: "ent-1", name: "Monthly Staff" }],
    manageable_group_ids: ["g-1"],
  });
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><PayGroupMembersPage /></QueryClientProvider>);
  const label = commitLabel({ kind: "payGroup", mode: "assign" });
  const at = html.indexOf(`>${label}</button>`);
  expect(at).toBeGreaterThan(-1);
  const button = html.slice(html.lastIndexOf("<button", at), at);
  expect(button).toContain('aria-disabled="true"');
  const describedBy = /aria-describedby="([^"]+)"/.exec(button)?.[1];
  expect(html).toMatch(new RegExp(`id="${describedBy}"[^>]*>${t("payroll.members.chooseFirst")}<`));
});

const provenance = "Carried forward from 2026 pending the 2027 notice (synthetic)";
const provisional: PayrollRate = { ...rate, code: "EMPLOYMENT_INSURANCE_EMPLOYEE", name: "Rate Alpha", provisional: true, provenance_ko: provenance };
const confirmed: PayrollRate = { ...rate, code: "NATIONAL_PENSION_EMPLOYEE", name: "Rate Beta", provisional: false };
const rowOf = (html: string, name: string) => html.split(/<\/tr>|role="row"/).find((row) => row.includes(name)) ?? "";

const lawUrl = "https://www.law.go.kr/%EB%B2%95%EB%A0%B9/%EA%B3%A0%EC%9A%A9%EB%B3%B4%ED%97%98%EB%B2%95";
const health: PayrollRate = { ...rate, code: "HEALTH_INSURANCE_TOTAL", name: "Rate Gamma", value: "719/10000", rate_num: 719, rate_den: 10000, source_url: lawUrl };

test("the reference console marks a provisional rate, reads a ratio as a percent and names its source without the address", () => {
  reads.set("/api/v1/payroll/pay-groups", { legal_entities: [{ id: "ent-1", name: "Entity A" }], items: [], manageable_group_ids: [] });
  reads.set("/api/v1/payroll/reference/rates", { adopted: true, country_code: "KR", items: [provisional, confirmed, health] });
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><PayrollReferenceConsole /></QueryClientProvider>);
  expect(rowOf(html, "Rate Alpha")).toContain(t("payroll.reference.provisional"));
  expect(rowOf(html, "Rate Beta")).not.toContain(t("payroll.reference.provisional"));
  expect(rowOf(html, "Rate Gamma")).toContain("7.19%");
  expect(rowOf(html, "Rate Gamma")).toContain(health.instrument_ko);
  expect(html).not.toContain("719/10000");
  expect(html).not.toContain("law.go.kr");
  expect(html).not.toContain(provenance);
});

test("the reference register marks a provisional rate without the register's research notes or the address", () => {
  const html = renderToStaticMarkup(<ReferenceRegister data={{ adopted: true, country_code: "KR", items: [provisional, confirmed, health] }} />);
  expect(rowOf(html, "Rate Alpha")).toContain(t("payroll.reference.provisional"));
  expect(rowOf(html, "Rate Beta")).not.toContain(t("payroll.reference.provisional"));
  expect(rowOf(html, "Rate Gamma")).toContain("7.19%");
  expect(html).not.toContain(provenance);
  expect(html).not.toContain("law.go.kr");
});

const runId = "00000000-0000-4000-8600-000000000011";
const summary = {
  run_id: runId, issued: 3, acknowledged: 1, total: 0, limit: 50, offset: 0, items: [],
  unlinked_employees: [
    { line_id: "l7", employee_id: "e7", employee_display_name: "Han Waiting" },
    { line_id: "l8", employee_id: null, employee_display_name: "Seo Unmatched" },
  ],
};

test("the delivery pane lists who is waiting for an account link", () => {
  reads.set("/api/v1/payroll/runs/{id}/payslip-delivery", summary);
  const detail = {
    run: { id: runId, status: "ISSUED" }, lines: [], disbursement: null,
  } as unknown as PayrollRunDetail;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="delivery" detail={detail} /></QueryClientProvider>,
  );
  expect(html).toContain(t("payrollRun.delivery.unlinkedTitle", { count: 2 }));
  expect(html).toContain("Han Waiting");
  expect(html).toContain("Seo Unmatched");
});

test("who can manage accounts invites each waiting person from the delivery pane, and nobody else is offered it", () => {
  reads.set("/api/v1/payroll/runs/{id}/payslip-delivery", summary);
  const detail = { run: { id: runId, status: "ISSUED" }, lines: [], disbursement: null } as unknown as PayrollRunDetail;
  const html = () => renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="delivery" detail={detail} /></QueryClientProvider>,
  );
  expect(html()).not.toContain(t("people.account.invite"));
  reads.set("/api/v1/me/authz", { capabilities: [{ feature: "user_manage", permission: "allow" }] });
  const people = html().match(/data-search="[^"]*invite[^"]*"/g);
  // One of the two waiting lines names no employee record, so there is nobody to invite.
  expect(people).toEqual([expect.stringContaining("e7")]);
});

test("the delivery list names each person from the delivery itself, never by an id fragment", () => {
  const issued = {
    line_id: "l9", employee_id: "e9e9e9e9-0000-4000-8000-000000000009", inbox_doc_id: "d9", issued_at: "2026-11-25T01:00:00Z",
    acknowledged_at: null, employee_display_name: "Lee Issued", employee_number: "S-009",
  };
  reads.set("/api/v1/payroll/runs/{id}/payslip-delivery", { ...summary, total: 1, unlinked_employees: [], items: [issued] });
  // The register's lines on screen are another page: the delivery does not depend on them.
  const detail = { run: { id: runId, status: "ISSUED" }, lines: [], disbursement: null } as unknown as PayrollRunDetail;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="delivery" detail={detail} /></QueryClientProvider>,
  );
  expect(html).toContain("Lee Issued");
  expect(html).not.toContain("e9e9e9e9");
});

test("the issue receipt says how many were issued and how many wait for a link", () => {
  expect(issuedReceipt(summary)).toBe(t("payrollRun.issuePayslips.doneWaiting", { issued: 3, waiting: 2 }));
  expect(issuedReceipt({ ...summary, unlinked_employees: [] })).toBe(t("payrollRun.issuePayslips.done"));
  expect(issuedReceipt({ ...summary, unlinked_employees: undefined })).toBe(t("payrollRun.issuePayslips.done"));
});

test("the delivery pane shows whom the bank file leaves unpaid and whose payslip is held", () => {
  reads.set("/api/v1/payroll/runs/{id}/payslip-delivery", {
    ...summary, unlinked_employees: [],
    unpaid_held: [{ line_id: "l5", employee_id: "e5", employee_display_name: "Kim Unpaid" }],
  });
  const detail = {
    run: { id: runId, status: "PAID" }, lines: [], disbursement: null,
    bank_transfer: {
      transfer_count: 3, total_transfer_won: 9_000_000, outstanding_won: 2_500_000,
      unpaid: [{ line_id: "l5", employee_id: "e5", employee_name: "Kim Unpaid", reason: "MISSING_BANK_ACCOUNT_ATTESTATION", net_pay_won: 2_500_000 }],
    },
  } as unknown as PayrollRunDetail;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}><RunLifecyclePane tab="delivery" detail={detail} /></QueryClientProvider>,
  );
  expect(html).toContain(t("payrollRun.unpaid.title", { count: 1, amount: fmtWon(2_500_000) }));
  expect(html).toContain(t("payroll.exports.bank.reason.MISSING_BANK_ACCOUNT_ATTESTATION"));
  expect(html).toContain(t("payrollRun.delivery.heldTitle", { count: 1 }));
  expect(html).not.toContain("MISSING_BANK_ACCOUNT_ATTESTATION");
});

test("the paid confirmation names whom the bank file leaves unpaid before it is attested", () => {
  const detail = {
    run: { id: runId, status: "DISBURSEMENT_SCHEDULED" }, lines: [], disbursement: null,
    bank_transfer: {
      transfer_count: 3, total_transfer_won: 9_000_000, outstanding_won: 2_500_000,
      unpaid: [{ line_id: "l5", employee_id: "e5", employee_name: "Kim Unpaid", reason: "OPEN_EXCEPTION", net_pay_won: 2_500_000 }],
    },
  } as unknown as PayrollRunDetail;
  // The attest sheet lists these rows while PAID is chosen; it renders in a portal, so the rows are read here.
  const unpaid = unpaidByBankFile(detail.bank_transfer)!;
  expect(unpaid.title).toBe(t("payrollRun.unpaid.title", { count: 1, amount: fmtWon(2_500_000) }));
  expect(unpaid.rows).toEqual([
    { key: "l5", name: "Kim Unpaid", reason: t("payroll.exports.bank.reason.OPEN_EXCEPTION"), net: fmtWon(2_500_000) },
  ]);
  expect(unpaidByBankFile({ ...detail.bank_transfer!, outstanding_won: 0, unpaid: [] })).toBeNull();
});
