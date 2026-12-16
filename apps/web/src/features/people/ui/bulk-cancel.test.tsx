// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { checklistRef } from "../../../reference/entity/api";
import { ApiError, myAccessQuery, type AccessEffective } from "../../../reference/authz/api";
import { refusalText } from "../../../reference/crud/present";
import { outcomeUnknown } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { cancelFailure, cancelReceipt, cancelRefusalText } from "../api/bulk-cancel";
import { BulkCancelRefused } from "./bulk-cancel-refused";
import { RosterBulk } from "./roster-bulk";

vi.mock("@tanstack/react-router", async (original) => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  useNavigate: () => () => {},
}));
beforeAll(() => loadCatalog("ko"));

const picked = { kind: "ids", ids: new Set(["a", "b"]) } as const;

/**
 * The selection bar for two picked people, with the tenant's phase as read and the scope of the reader's employee edit
 * grant (`undefined` phase or a `null` scope: that read is still pending).
 */
async function bar(phase?: "SETUP" | "OPERATING", scope: AccessEffective["entries"][number]["scope"]["kind"] | null = "TENANT") {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  if (phase) await client.fetchQuery({ ...checklistRef, queryFn: async () => ({ phase, steps: [], done: 0, total: 0 }) as never });
  if (scope) await client.fetchQuery({ ...myAccessQuery, queryFn: async () => ({ is_ops: false, entries: [{ grant_id: "grant", role_name_ko: "held", domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind: scope } }] }) as AccessEffective });
  return renderToStaticMarkup(<QueryClientProvider client={client}><RosterBulk sel={picked} rows={[]} total={2} query={{}} onClear={() => {}} /></QueryClientProvider>);
}

// The bulk registration cancel destroys personal data and exists only before go-live: after it, and before the phase is known,
// the selection bar does not draw it at all (the server refuses it after go-live as phase_not_setup).
test("the selection bar offers the registration cancel only while the tenant sets up", async () => {
  const label = `>${t("crud.bulkCancel.open", { count: 2 })}</button>`;
  expect(await bar("SETUP")).toContain(label);
  expect(await bar("OPERATING")).not.toContain(label);
  expect(await bar()).not.toContain(label);
  expect(await bar("OPERATING")).toContain(`>${t("crud.bulkExit.open", { count: 2 })}</button>`);
});

// The server cancels registrations for an org-wide employee manager only (scope_tenant_wide_only otherwise): a manager
// held on one workplace or legal entity, or a reader whose access is still being read, is not offered it.
test("the selection bar offers the registration cancel only to an org-wide employee manager", async () => {
  const label = `>${t("crud.bulkCancel.open", { count: 2 })}</button>`;
  expect(await bar("SETUP", "TENANT")).toContain(label);
  expect(await bar("SETUP", "WORKPLACE")).not.toContain(label);
  expect(await bar("SETUP", "LEGAL_ENTITY")).not.toContain(label);
  expect(await bar("SETUP", null)).not.toContain(label);
  expect(await bar("SETUP", "WORKPLACE")).toContain(`>${t("crud.bulkExit.open", { count: 2 })}</button>`);
});

// Partial success: the receipt counts those cancelled and lists everyone refused by name, each with the way out its
// refusal names (unlink the account first, and so on), or the server's own words for a code without copy.
test("the receipt counts the cancelled and lists each refused person with the way out", () => {
  const names = new Map([["a", "Avery Kim"], ["b", "Blair Park"], ["c", "Casey Lee"], ["d", "Drew Choi"]]);
  const receipt = cancelReceipt([
    { employee_id: "a", ok: true },
    { employee_id: "b", ok: false, code: "account_linked", message: "a sign-in account is linked" },
    { employee_id: "c", ok: false, code: "not_found", message: "employee was not found" },
    { employee_id: "d", ok: false, code: "something_new", message: "the server's own words" },
  ], names);
  expect(receipt.message).toBe(t("crud.bulkCancel.done", { ok: 1, refused: 3 }));
  expect(receipt.refused.map((r) => r.name)).toEqual(["Blair Park", "Casey Lee", "Drew Choi"]);
  const html = renderToStaticMarkup(<BulkCancelRefused refused={receipt.refused} />);
  expect(html).toContain(`aria-label="${t("crud.bulkCancel.refused", { count: 3 })}"`);
  expect(html).toContain(t("crud.refused.account_linked"));
  expect(html).toContain(t("crud.bulkCancel.refusal.not_found"));
  expect(html).toContain("the server&#x27;s own words");
  expect(html).not.toContain("Avery Kim");
});

// A refusal of the whole request reads as its way out in the dialog; the shared end-refusal copy is not widened.
test("the dialog words a whole-request refusal by its own copy, then the shared one", () => {
  expect(cancelRefusalText("phase_not_setup")).toBe(t("crud.bulkCancel.refusal.phase_not_setup"));
  expect(cancelRefusalText("import_applying")).toBe(t("crud.refused.import_applying"));
  expect(cancelRefusalText("import_rollback_queued")).toBe(t("crud.refused.import_rollback_queued"));
  expect(refusalText("not_found")).toBeUndefined();
});

// The cancel runs in one transaction: a server failure or the request timeout (503) undoes it whole, so the dialog says
// nobody was cancelled and takes the same click again, instead of asking to check an outcome that is already known.
test("a server failure or timeout reads as nobody cancelled, to send again", () => {
  for (const failed of [new ApiError(503, "unavailable", "service temporarily unavailable"), new ApiError(500, "internal", "")]) {
    const shown = cancelFailure(failed);
    expect(outcomeUnknown(shown)).toBe(false);
    expect(cancelRefusalText((shown as ApiError).code)).toBe(t("crud.bulkCancel.refusal.setup_deletes_not_applied"));
  }
  const refused = new ApiError(409, "phase_not_setup", "");
  expect(cancelFailure(refused)).toBe(refused);
  // A dropped connection may still have reached the server: its outcome stays to be checked.
  expect(outcomeUnknown(cancelFailure(new TypeError("Failed to fetch")))).toBe(true);
});

// The dialog's own words for it, not the generic unknown-outcome check. A gateway's bare 502 or 504 carries no answer
// from the server, so whether the cancel committed is not known: that one stays an outcome to check.
test("the dialog says nobody was cancelled, and a gateway's bare 5xx stays to be checked", () => {
  const html = renderToStaticMarkup(<CommandError error={cancelFailure(new ApiError(503, "unavailable", "service temporarily unavailable"))} own={cancelRefusalText} />);
  expect(html).toContain(t("crud.bulkCancel.refusal.setup_deletes_not_applied"));
  expect(html).not.toContain(t("requestOutcome.checking"));
  expect(outcomeUnknown(cancelFailure(new ApiError(504, "http_504", "Gateway Timeout", [], undefined, false)))).toBe(true);
});
