// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { loadCatalog, t } from "@console/i18n";
import { ApiError, myAccessQuery, type AccessEffective } from "../../../reference/authz/api";
import { BankAccountField, BankAccountRow } from "./bank-account-field";

// Server rendering never fetches, so the reads are recorded as asked: whether a query is enabled is what would fetch.
const asked = vi.hoisted(() => [] as { enabled?: unknown }[]);
vi.mock("@tanstack/react-query", async (actual) => {
  const query = await actual<typeof import("@tanstack/react-query")>();
  return { ...query, useQuery: ((options, client) => { asked.push(options); return query.useQuery(options, client); }) as typeof query.useQuery };
});

beforeAll(() => loadCatalog("ko"));

const account = {
  bank_code: "088", bank_name: "Synthetic Bank", account_last4: "6789", holder_name: "Kim Synthetic",
  source: "HR", recorded_at: "2026-12-01T00:00:00Z", confirmed_at: null as string | null, doubt: undefined as "NAME_DIFFERS" | "UNKNOWN_CODE" | undefined,
};
const row = (data: { account: typeof account | null; can_edit: boolean; can_confirm?: boolean; sole_holder?: { payload_hash: string; notice_count: number; self_receipt: boolean; review_due_at: string } }, revealable = true) => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}>
    <BankAccountRow employeeId="person" who="Kim Synthetic" revealable={revealable} q={{ isPending: false, error: null, data: { employee_id: "person", can_confirm: false, ...data }, refetch: () => {} }} />
  </QueryClientProvider>);
  client.clear();
  return html.replace(/<[^>]+>/g, " ");
};

test("an account shows its bank and last four digits, the reveal and the unconfirmed mark, never the number", () => {
  const text = row({ account, can_edit: true });
  expect(text).toContain("Synthetic Bank ••••6789");
  expect(text).toContain(t("identifiers.bank.unconfirmed"));
  expect(text).toContain(t("empCard.reveal.show"));
  expect(text).toContain(t("identifiers.bank.change"));
});

test("a bank whose name and code do not fit is said beside the account, naming the code", () => {
  const doubted = row({ account: { ...account, doubt: "NAME_DIFFERS" }, can_edit: true });
  expect(doubted).toContain(t("identifiers.bank.doubt.NAME_DIFFERS", { code: "088" }));
  expect(row({ account, can_edit: true })).not.toContain(t("identifiers.bank.doubt.NAME_DIFFERS", { code: "088" }));
});

test("the whole number opens only for a holder of the Bank export grant, as the transfer file does", () => {
  expect(row({ account, can_edit: true }, false)).not.toContain(t("empCard.reveal.show"));
});

test("a confirmed account drops the mark, and without the edit grant there is nothing to change", () => {
  const text = row({ account: { ...account, confirmed_at: "2026-12-02T00:00:00Z" }, can_edit: false });
  expect(text).not.toContain(t("identifiers.bank.unconfirmed"));
  expect(text).not.toContain(t("identifiers.bank.change"));
  expect(text).not.toContain(t("identifiers.bank.record"));
});

test("none on file says so and offers the entry to an edit holder", () => {
  const text = row({ account: null, can_edit: true });
  expect(text).toContain(t("identifiers.bank.none"));
  expect(text).toContain(t("identifiers.bank.record"));
});

test("a second Bank holder is offered the confirmation of HR's entry; whoever entered it is not", () => {
  expect(row({ account, can_edit: true, can_confirm: true })).toContain(t("identifiers.bank.secondConfirm"));
  expect(row({ account, can_edit: true })).not.toContain(t("identifiers.bank.secondConfirm"));
});

test("a reader refused the account at this person sees the row closed, with nothing to retry", () => {
  const client = new QueryClient();
  const refused = new ApiError(403, "out_of_scope", "outside the grant");
  const html = renderToStaticMarkup(<QueryClientProvider client={client}>
    <BankAccountRow employeeId="person" who="Kim Synthetic" q={{ isPending: false, error: refused, data: undefined, refetch: () => {} }} />
  </QueryClientProvider>).replace(/<[^>]+>/g, " ");
  expect(html).toContain(t("people.field.restricted"));
  expect(html).not.toContain(t("common.retry"));
});

test("a reader with no Bank grant anywhere is not asked for the account: the row is closed", async () => {
  const client = new QueryClient();
  await client.fetchQuery({ ...myAccessQuery, queryFn: async () => ({ is_ops: false, entries: [] }) as unknown as AccessEffective });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><BankAccountField employeeId="person" who="Kim Synthetic" /></QueryClientProvider>);
  expect(html.replace(/<[^>]+>/g, " ")).toContain(t("people.field.restricted"));
  expect(asked.filter((o) => JSON.stringify(o).includes("/bank-account")).map((o) => o.enabled)).toEqual([false]);
});

test("the only Bank holder is offered the confirmation alone only when the server offers it", () => {
  const sole_holder = { payload_hash: "a".repeat(64), notice_count: 1, self_receipt: true, review_due_at: "2027-01-05" };
  expect(row({ account, can_edit: true, sole_holder })).toContain(t("identifiers.bank.soleConfirm"));
  expect(row({ account, can_edit: true })).not.toContain(t("identifiers.bank.soleConfirm"));
  expect(row({ account, can_edit: false, sole_holder })).not.toContain(t("identifiers.bank.soleConfirm"));
});
