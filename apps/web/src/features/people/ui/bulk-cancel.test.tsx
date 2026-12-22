// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { checklistRef } from "../../../reference/entity/api";
import { myAccessQuery, type AccessEffective } from "../../../reference/authz/api";
import { refusalText } from "../../../reference/crud/present";
import { CANCEL_JOBS, jobsQuery, jobText, refusedPages } from "../../../reference/bulk-job/api";
import { cancelRefusalText } from "../api/bulk-cancel";
import { allMatchingEmployees, freshMatching } from "../api/matching";
import { BulkJobStrip } from "../../../reference/bulk-job/ui/bulk-job-strip";
import { queryPath } from "../../../lib/query";
import { RosterBulk } from "./roster-bulk";

const jobsRead = (options: object) => String(queryPath(options as Parameters<typeof queryPath>[0])).includes("/bulk-jobs");
// SSR has no mount cycle. Exercise both the pre-mount cache and a completed server read.
const jobRead = vi.hoisted(() => ({ completed: true, placeholder: false, denied: false, refusals: true }));
vi.mock("@tanstack/react-query", async (original) => {
  const actual = await original<typeof import("@tanstack/react-query")>();
  return {
    ...actual,
    useQuery: (options: Parameters<typeof actual.useQuery>[0]) => {
      const result = actual.useQuery(options);
      if (!jobsRead(options)) return result;
      return { ...result, isFetchedAfterMount: jobRead.completed, isPlaceholderData: jobRead.placeholder,
        isSuccess: result.isSuccess && !jobRead.denied, isFetching: !jobRead.completed };
    },
    useInfiniteQuery: (options: Parameters<typeof actual.useInfiniteQuery>[0]) => {
      const result = actual.useInfiniteQuery(options);
      if (!jobsRead(options)) return result;
      return { ...result, isFetchedAfterMount: jobRead.refusals, isFetching: !jobRead.refusals };
    },
  };
});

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

type Job = Parameters<typeof jobText>[0];
/** A registration cancel job of 1,029 people as the server reads it, in `state`, with any counts given. */
const job = (state: Job["state"], counts: Partial<Job> = {}): Job => ({
  id: "job-1", act: "setup_delete", state, total: 1029, done: 0, refused: 0, failed: 0, pending: 1029,
  created_at: new Date().toISOString(), started_at: null,
  finished_at: state === "queued" || state === "running" || state === "stopping" ? null : new Date().toISOString(), ...counts,
});


/** The roster's job line with the caller's jobs as the server lists them, in setup, for an org-wide employee manager. */
async function strip(jobs: Job[], client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } }), refused: unknown[] = [], next: string | null = null) {
  await client.fetchQuery({ ...checklistRef, queryFn: async () => ({ phase: "SETUP", steps: [], done: 0, total: 0 }) as never });
  await client.fetchQuery({ ...myAccessQuery, queryFn: async () => ({ is_ops: false, entries: [{ grant_id: "grant", role_name_ko: "held", domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind: "TENANT" } }] }) as AccessEffective });
  await client.fetchQuery({ ...jobsQuery("setup_delete"), queryFn: async () => ({ items: jobs }) as never });
  if (jobs[0]) await client.fetchInfiniteQuery({ ...refusedPages(jobs[0].id), queryFn: async () => ({ items: refused, next_cursor: next }) as never });
  return { client, html: renderToStaticMarkup(<QueryClientProvider client={client}><BulkJobStrip of={CANCEL_JOBS} offered /></QueryClientProvider>) };
}

// The job is the server's: the roster reads the caller's newest one, so its progress (with a stop) shows wherever the
// roster is opened again, and nothing is sent from the browser in pieces.
test("a running cancel job shows its progress and a stop, and shows again when the roster is opened afresh", async () => {
  const running = job("running", { done: 400, refused: 20, pending: 609 });
  const first = await strip([running]);
  expect(first.html).toContain(t("crud.bulkCancel.progress", { done: 420, total: 1029 }));
  expect(first.html).toContain(`>${t("crud.bulkCancel.stop")}</button>`);
  // Leaving the roster and coming back mounts a new line from the same read.
  const again = renderToStaticMarkup(<QueryClientProvider client={first.client}><BulkJobStrip of={CANCEL_JOBS} offered /></QueryClientProvider>);
  expect(again).toContain(t("crud.bulkCancel.progress", { done: 420, total: 1029 }));
  const stopping = await strip([job("stopping", { done: 480, pending: 549 })]);
  expect(stopping.html).toContain(t("crud.bulkCancel.stopping", { done: 480, total: 1029 }));
  // Stopping keeps the line's shape: the stop stays in place, disabled, rather than leaving a gap.
  expect(stopping.html).toMatch(new RegExp(`<button aria-disabled="true"[^>]*>${t("crud.bulkCancel.stop")}</button>`));
  expect((await strip([job("queued")])).html).toContain(t("crud.bulkCancel.queued", { total: 1029 }));
  expect((await strip([])).html).toBe("");
});

test("a disabled, stale, placeholder or denied job never exposes a cached name or stop button", async () => {
  const done = job("done", { done: 1028, refused: 1, pending: 0 });
  const { client } = await strip([done], undefined, [{ employee_id: "a", name: "Private name" }]);
  const off = renderToStaticMarkup(<QueryClientProvider client={client}><BulkJobStrip of={CANCEL_JOBS} offered={false} /></QueryClientProvider>);
  expect(off).toBe("");
  try {
    for (const [completed, placeholder, denied] of [[false, false, false], [true, true, false], [true, false, true]]) {
      Object.assign(jobRead, { completed, placeholder, denied });
      expect((await strip([done], client, [{ employee_id: "a", name: "Private name" }])).html).toBe("");
      expect((await strip([job("running")], client)).html).toBe("");
    }
  } finally {
    Object.assign(jobRead, { completed: true, placeholder: false, denied: false });
  }
});

// The refused names come from a read made for this line: a page cached before it, by another mount or another
// account's session, is not drawn while the server answers again, though the receipt's count is.
test("a receipt shows refused names only from a read made since it was drawn", async () => {
  const done = job("done", { done: 1028, refused: 1, pending: 0 });
  try {
    jobRead.refusals = false;
    const { html } = await strip([done], undefined, [{ employee_id: "a", name: "Private name" }]);
    expect(html).toContain(`>${t("uiReceipt.dismiss")}</button>`);
    expect(html).not.toContain("Private name");
  } finally {
    jobRead.refusals = true;
  }
  expect((await strip([done], undefined, [{ employee_id: "a", name: "Private name" }])).html).toContain("Private name");
});

// Partial success: the receipt counts those cancelled and lists everyone refused by name, each with the way out its
// refusal names (unlink the account first, and so on), or the server's own words for a code without copy.
test("a finished job's receipt counts the cancelled and lists each refused person with the way out", async () => {
  const done = job("done", { done: 1026, refused: 3, pending: 0 });
  const { html } = await strip([done], undefined, [
    { employee_id: "b", name: "Blair Park", state: "refused", code: "account_linked", message: "a sign-in account is linked", processed_at: null },
    { employee_id: "c", state: "refused", code: "not_found", message: "employee was not found", processed_at: null },
    { employee_id: "d", name: "Drew Choi", state: "refused", code: "something_new", message: "the server's own words", processed_at: null },
  ]);
  expect(html).toContain(t("crud.bulkCancel.done", { ok: 1026, refused: 3 }));
  expect(html).toContain(`aria-label="${t("crud.bulkCancel.refused", { count: 3 })}"`);
  expect(html).toContain("Blair Park");
  expect(html).toContain(t("crud.refused.account_linked"));
  expect(html).toContain(t("crud.bulkCancel.refusal.not_found"));
  expect(html).toContain("the server&#x27;s own words");
  expect(html).toContain(`>${t("uiReceipt.dismiss")}</button>`);
});

// A select-all of 50,000 can leave thousands refused: the receipt names the whole count, lists the first page and
// offers the next, rather than stopping at one page with nothing to say more exist.
test("a receipt with more refused people than one page counts them all and offers the next page", async () => {
  const done = job("done", { done: 47_000, refused: 3_000, pending: 0, total: 50_000 });
  const page = [{ employee_id: "b", name: "Blair Park", state: "refused", code: "out_of_scope", processed_at: null }];
  const { html } = await strip([done], undefined, page, "b");
  expect(html).toContain(`aria-label="${t("crud.bulkCancel.refused", { count: 3_000 })}"`);
  expect(html).toContain("Blair Park");
  expect(html).toContain(`>${t("crud.bulkJob.refusedMore", { shown: 1, total: 3_000 })}</button>`);
  expect(html).toContain(`>${t("crud.bulkJob.refusedCsv", { count: 3_000 })}</button>`);
  const last = await strip([done], undefined, page, null);
  expect(last.html).not.toContain(t("crud.bulkJob.refusedMore", { shown: 1, total: 3_000 }));
});

// A refusal of the whole request reads as its way out in the dialog; the shared end-refusal copy is not widened.
test("the dialog words a whole-request refusal by its own copy, then the shared one", () => {
  expect(cancelRefusalText("phase_not_setup")).toBe(t("crud.bulkCancel.refusal.phase_not_setup"));
  expect(cancelRefusalText("import_applying")).toBe(t("crud.refused.import_applying"));
  expect(cancelRefusalText("import_rollback_queued")).toBe(t("crud.refused.import_rollback_queued"));
  expect(refusalText("not_found")).toBeUndefined();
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
  const people = Array.from({ length: 2345 }, (_, i) => ({ id: `p${i}` }));
  const pages = new Map([[undefined, 0], ["c1", 1000], ["c2", 2000]] as [string | undefined, number][]);
  const read = async (cursor?: string) => {
    const at = pages.get(cursor)!;
    return { items: people.slice(at, at + 1000), next_cursor: at + 1000 < people.length ? `c${at / 1000 + 1}` : null } as never;
  };
  expect((await allMatchingEmployees({}, undefined, read)).items).toHaveLength(2345);
  const stuck = async () => ({ items: people.slice(0, 1000), next_cursor: "same" }) as never;
  expect((await allMatchingEmployees({}, undefined, stuck)).items).toHaveLength(2000);
});

// A select-all resolves from a read made for this open: an earlier open's list is not used while it is read again.
test("a select-all resolves only from a read that is not being refreshed", () => {
  const items = [{ id: "a" }] as never[];
  expect(freshMatching({ data: { items }, isFetching: true })).toBeUndefined();
  expect(freshMatching({ data: { items }, isFetching: false })?.items).toBe(items);
});
