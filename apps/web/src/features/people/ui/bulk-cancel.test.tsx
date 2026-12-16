// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { checklistRef } from "../../../reference/entity/api";
import { ApiError, myAccessQuery, type AccessEffective } from "../../../reference/authz/api";
import { refusalText } from "../../../reference/crud/present";
import { outcomeUnknown } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { cancelFailure, cancelInChunks, cancelReceipt, cancelRefusalText, SETUP_DELETES_PER_REQUEST } from "../api/bulk-cancel";
import { allMatchingEmployees, freshMatching } from "../api/matching";
import { BulkCancelRefused } from "./bulk-cancel-refused";
import { RosterBulk } from "./roster-bulk";

vi.mock("@tanstack/react-router", async (original) => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  useNavigate: () => () => {},
}));
beforeAll(() => loadCatalog("ko"));

const picked = { kind: "ids", ids: new Set(["a", "b"]) } as const;
const everyone = { kind: "all", excluded: new Set<string>() } as const;

/**
 * The selection bar for two picked people, with the tenant's phase as read and the scope of the reader's employee edit
 * grant (`undefined` phase or a `null` scope: that read is still pending).
 */
async function bar(phase?: "SETUP" | "OPERATING", scope: AccessEffective["entries"][number]["scope"]["kind"] | null = "TENANT", sel: Parameters<typeof RosterBulk>[0]["sel"] = picked, total = 2) {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  if (phase) await client.fetchQuery({ ...checklistRef, queryFn: async () => ({ phase, steps: [], done: 0, total: 0 }) as never });
  if (scope) await client.fetchQuery({ ...myAccessQuery, queryFn: async () => ({ is_ops: false, entries: [{ grant_id: "grant", role_name_ko: "held", domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind: scope } }] }) as AccessEffective });
  return renderToStaticMarkup(<QueryClientProvider client={client}><RosterBulk sel={sel} rows={[]} total={total} query={{}} onClear={() => {}} /></QueryClientProvider>);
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

const ok = (ids: string[]) => ({ results: ids.map((employee_id) => ({ employee_id, ok: true })) });
const ids = (n: number) => Array.from({ length: n }, (_, i) => `p${i}`);

// The server takes a bounded number of people per request; a bigger selection goes as one request after another, each
// answered before the next is sent, and the receipt counts them all.
test("a selection over one request's size goes in sequential requests, and the receipt counts them all", async () => {
  const sent: number[] = [];
  const progress: number[] = [];
  let open = 0;
  const run = await cancelInChunks(ids(1029), async (chunk) => {
    expect(open).toBe(0);
    open += 1;
    sent.push(chunk.length);
    await Promise.resolve();
    open -= 1;
    return ok(chunk);
  }, (done) => progress.push(done), 500);
  expect(sent).toEqual([500, 500, 29]);
  expect(progress).toEqual([500, 1000, 1029]);
  expect(run.results.map((r) => r.employee_id)).toEqual(ids(1029));
  expect(run.rest).toBeUndefined();
  expect(cancelReceipt(run.results, new Map(), run.rest).message).toBe(t("crud.bulkCancel.done", { ok: 1029, refused: 0 }));
});

// A later request that fails stops the run: what was cancelled stays counted, and the rest is named by what is known
// of it. The server's own failure undid that request whole (try again); a gateway's bare 5xx or a dropped connection
// says nothing of it (check the roster); a refusal of the whole request says why.
test("a failed later request stops the run and the receipt names the rest by what is known", async () => {
  const failOnSecond = (error: unknown) => {
    let calls = 0;
    return (chunk: string[]) => (calls++ === 1 ? Promise.reject(cancelFailure(error)) : Promise.resolve(ok(chunk)));
  };
  const server = await cancelInChunks(ids(1200), failOnSecond(new ApiError(503, "unavailable", "")), () => {}, 500);
  expect(server.results).toHaveLength(500);
  expect(server.rest?.ids).toEqual(ids(1200).slice(500));
  const done = t("crud.bulkCancel.done", { ok: 500, refused: 0 });
  expect(cancelReceipt(server.results, new Map(), server.rest).message).toBe(`${done} · ${t("crud.bulkCancel.rest.notApplied", { count: 700 })}`);
  const gateway = await cancelInChunks(ids(1200), failOnSecond(new ApiError(504, "http_504", "", [], undefined, false)), () => {}, 500);
  expect(cancelReceipt(gateway.results, new Map(), gateway.rest).message).toBe(`${done} · ${t("crud.bulkCancel.rest.unknown", { count: 700 })}`);
  const refused = await cancelInChunks(ids(1200), failOnSecond(new ApiError(409, "phase_not_setup", "")), () => {}, 500);
  expect(cancelReceipt(refused.results, new Map(), refused.rest).message)
    .toBe(`${done} · ${t("crud.bulkCancel.rest.refused", { count: 700, reason: t("crud.bulkCancel.refusal.phase_not_setup") })}`);
  // The first request's failure is the dialog's: nobody was cancelled.
  await expect(cancelInChunks(ids(1200), () => Promise.reject(cancelFailure(new ApiError(503, "unavailable", ""))), () => {}, 500)).rejects.toBeInstanceOf(ApiError);
});

// Select-all takes the whole filter, and every bulk command takes it: each goes in as many requests as it needs.
test("a select-all over one request's size offers every bulk command, with no limit", async () => {
  const html = await bar("SETUP", "TENANT", everyone, 1029);
  for (const label of [t("crud.bulkCancel.open", { count: 1029 }), t("crud.bulkExit.open", { count: 1029 }), t("renew.open", { count: 1029 }), t("bulkGrid.open", { count: 1029 }), t("people.bulk.open", { count: 1029 })]) {
    expect(html).toContain(`>${label}</button>`);
  }
  expect(html).not.toContain("aria-disabled");
});

// A select-all becomes ids by reading the whole filter, a page after another (the list returns at most 1,000), and a
// repeated cursor ends the read instead of looping.
test("a select-all reads every page of the filter", async () => {
  const people = ids(2345).map((id) => ({ id }));
  const pages = new Map([[undefined, 0], ["c1", 1000], ["c2", 2000]] as [string | undefined, number][]);
  const read = async (cursor?: string) => {
    const at = pages.get(cursor)!;
    return { items: people.slice(at, at + 1000), next_cursor: at + 1000 < people.length ? `c${at / 1000 + 1}` : null } as never;
  };
  expect((await allMatchingEmployees({}, undefined, read)).items).toHaveLength(2345);
  const stuck = async () => ({ items: people.slice(0, 1000), next_cursor: "same" }) as never;
  expect((await allMatchingEmployees({}, undefined, stuck)).items).toHaveLength(2000);
});

// A bigger request than the server takes would be refused (422) on every request; and one request at the worst cost
// measured (550 people on a debug build and a cold, contended database did not finish in 30 s: at least 54.6 ms a person)
// must stay within a third of the server's 30 s deadline.
test("the browser sends at most the server's per-request count, sized to a third of its deadline at the worst cost", () => {
  const spec = createRequire(import.meta.url)("js-yaml").load(readFileSync("backend/openapi/openapi.yaml", "utf8"));
  expect(SETUP_DELETES_PER_REQUEST).toBeLessThanOrEqual(spec.components.schemas.BulkSetupDeleteRequest.properties.employee_ids.maxItems);
  expect(SETUP_DELETES_PER_REQUEST * 54.6).toBeLessThanOrEqual(30_000 / 3);
});

// A run can be stopped (the sheet's stop control, or leaving the screen): the request on the wire finishes, nothing more
// is sent, and the receipt names the rest as not cancelled.
test("a stopped run sends nothing more and names the rest as not cancelled", async () => {
  const stop = new AbortController();
  const sent: number[] = [];
  const run = await cancelInChunks(ids(1200), async (chunk) => {
    sent.push(chunk.length);
    stop.abort();
    return ok(chunk);
  }, () => {}, 500, stop.signal);
  expect(sent).toEqual([500]);
  expect(run.rest?.ids).toEqual(ids(1200).slice(500));
  expect(cancelReceipt(run.results, new Map(), run.rest).message)
    .toBe(`${t("crud.bulkCancel.done", { ok: 500, refused: 0 })} · ${t("crud.bulkCancel.rest.stopped", { count: 700 })}`);
});

// A select-all resolves from a read made for this open: an earlier open's list is not used while it is read again.
test("a select-all resolves only from a read that is not being refreshed", () => {
  const items = [{ id: "a" }] as never[];
  expect(freshMatching({ data: { items }, isFetching: true })).toBeUndefined();
  expect(freshMatching({ data: { items }, isFetching: false })?.items).toBe(items);
});
