// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { changeQuery } from "../api";
import { ApiError } from "../../../reference/authz/api";
import { DecisionRefusal } from "./change-decision";
import { OrgChange } from "./org-change-record";
import { unitsQuery } from "../../../reference/org/api";

const toggleState = vi.hoisted(() => ({ orgChrome: false }));
// The signed-in user and their rights, as a test sets them; by default nobody is signed in and the real rights apply.
const viewer = vi.hoisted(() => ({ me: undefined as string | undefined, canDraft: false, settling: false, checking: false }));
vi.mock("./use-org-change-record", async original => {
  const real = await original<typeof import("./use-org-change-record")>();
  return { useOrgChangeRecord: (...args: Parameters<typeof real.useOrgChangeRecord>) => ({ ...real.useOrgChangeRecord(...args), ...(viewer.settling && { settling: true, report: undefined }), ...(viewer.checking && { checking: true }) }) };
});
vi.mock("../api", async original => ({ ...await original<typeof import("../api")>(), me: () => viewer.me }));
vi.mock("../../../reference/authz/ui/use-can", async original => {
  const real = await original<typeof import("../../../reference/authz/ui/use-can")>();
  return { ...real, useCan: () => { const can = real.useCan(); return viewer.canDraft ? () => true : can; } };
});
vi.mock("../../../lib/release-toggles", () => ({
  useReleaseToggle: (name: string) => name === "org-chrome" && toggleState.orgChrome,
}));
vi.mock("../../../experience/dom", async original => ({
  ...await original<typeof import("../../../experience/dom")>(),
  useActiveExperienceId: () => "console",
}));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  toggleState.orgChrome = false;
  viewer.me = undefined;
  viewer.canDraft = false;
  viewer.settling = false;
  viewer.checking = false;
});
type Detail = components["schemas"]["OrgChangeDetail"];
const written: Detail = {
  id: "applied-change", code: "OC-2026-0001", kind: "REORG", status: "APPLIED",
  target: { kind: "ORG_UNIT", ref: "unit", label: "Platform team" },
  effectiveDate: "2026-12-01", reason: "Team restructure", headcount: 1, siteCount: 0, teamCount: 1,
  draftedBy: "drafter", draftedByName: "Synthetic HR", createdAt: "2026-12-01T00:10:00Z", updatedAt: "2026-12-01T00:10:00Z",
  proposal: [], approvalSteps: [], settlementItems: [], events: [],
};
const routed: Detail = {
  ...written, id: "routed-change", status: "IN_APPROVAL",
  approvalSteps: [{ id: "step-1", stepOrder: 1, roleKey: "hr", decision: "PENDING", decidedByName: null }],
};

async function render(record: Detail, cached: Detail[] = [], items: components["schemas"]["OrgUnitHead"][] | "failed" = []) {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  for (const other of [record, ...cached]) await client.fetchQuery({ ...changeQuery(other.id), queryFn: async () => other });
  await client.fetchQuery({ ...unitsQuery, queryFn: async () => { if (items === "failed") throw new ApiError(503, "unavailable", "down"); return { items }; } }).catch(() => undefined);
  const root = createRootRoute();
  const app = createRoute({ getParentRoute: () => root, id: "app" });
  const detail = createRoute({ getParentRoute: () => app, path: "/org/changes/$id", component: OrgChange });
  const router = createRouter({ routeTree: root.addChildren([app.addChildren([detail])]), history: createMemoryHistory({ initialEntries: [`/org/changes/${record.id}`] }) });
  await router.load();
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  client.clear();
  return html;
}

// A change that is not routed (the default) is written and applied, never drafted for approval: its record names who wrote it.
test("an unrouted change's Console record says who wrote it, and nothing of an approval document", async () => {
  const html = await render(written);
  expect(html).toContain(written.reason);
  expect(html).toContain(t("orgChange.field.author"));
  expect(html).toContain(t("orgChange.field.writtenOn"));
  for (const term of [t("approvals.title"), t("approvals.field.requester"), t("approvals.field.requestedAt")]) expect(html, term).not.toContain(term);
});

test("a routed change's Console record keeps the approval document's drafter and drafting date", async () => {
  const html = await render(routed);
  expect(html).toContain(t("approvals.field.requester"));
  expect(html).toContain(t("approvals.field.requestedAt"));
  expect(html).not.toContain(t("orgChange.field.author"));
});

test("a scheduled change says once when it applies, by the server's own instant", async () => {
  const html = await render({ ...written, id: "scheduled", status: "APPROVED", effectiveDate: "2099-12-01", applies_at: "2099-11-30T17:30:00Z" });
  expect(html).toContain(`${fmtDate("2099-12-01")} 02:30`);
  expect(html.match(/02:30/g)).toHaveLength(1);
  expect(html).not.toContain("KST");
});

// A redraft names the rejected change it replaces: the record links back to it, so the approver can read why it was rejected.
const rejected: Detail = { ...written, id: "rejected-change", code: "OC-2026-0001", status: "REJECTED" };
const redraft: Detail = { ...routed, id: "redraft-change", code: "OC-2026-0002", supersedesId: rejected.id };
const recordLinks = (html: string) => [...html.matchAll(/<a [^>]*href="\/org\/changes\/([^"?]+)"[^>]*>(.*?)<\/a>/g)].map(([, id, body]) => ({ id, text: body!.replace(/<[^>]+>/g, " ") }));

test("a redraft's Console record links to the rejected change it replaces, by that change's code", async () => {
  const links = recordLinks(await render(redraft, [rejected]));
  expect(links).toHaveLength(1);
  expect(links[0]!.id).toBe(rejected.id);
  expect(links[0]!.text).toContain(t("orgChange.supersedes", { code: rejected.code }));
});

test("until the replaced change is read, and for a change that replaces none, the record links to no other change", async () => {
  const waiting = await render(redraft);
  expect(recordLinks(waiting)).toEqual([]);
  expect(waiting).toContain(t("orgChange.related"));
  const none = await render(routed, [rejected]);
  expect(recordLinks(none)).toEqual([]);
  expect(none).not.toContain(t("orgChange.related"));
});

// Returned for changes, the change is back with its drafter: anyone else reads that, never that it was taken further.
test("a returned change's record says only its drafter edits and resubmits it", async () => {
  const returned: Detail = { ...routed, id: "returned-change", status: "RETURNED", approvalSteps: [{ ...routed.approvalSteps[0]!, decision: "RETURNED", decidedByName: "Synthetic approver" }] };
  viewer.canDraft = true;
  viewer.me = "another-admin";
  const other = await render(returned);
  expect(other).toContain(t("orgChange.next.returned.readOnly"));
  expect(other).not.toContain(t("orgChange.edit"));
  viewer.me = returned.draftedBy;
  const drafter = await render(returned);
  expect(drafter).not.toContain(t("orgChange.next.returned.readOnly"));
  expect(drafter).toContain(`>${t("orgChange.edit")}<`);
});

test("an org decision the tenant guards with a passkey points to the same document in Approvals", async () => {
  const root = createRootRoute();
  const view = (error: unknown) => createRoute({ getParentRoute: () => root, path: "/", component: () => <DecisionRefusal error={error} changeId="change-1" /> });
  const html = async (error: unknown) => {
    const router = createRouter({ routeTree: root.addChildren([view(error)]), history: createMemoryHistory({ initialEntries: ["/"] }) });
    await router.load();
    return renderToStaticMarkup(<RouterProvider router={router} />);
  };
  const guarded = await html(new ApiError(428, "passkey_step_up_required", "step up"));
  expect(guarded).toContain(t("orgChange.decide.passkeyInInbox"));
  expect(guarded).toContain(`href="/approvals/${encodeURIComponent("org_change:change-1")}"`);
  const other = await html(new ApiError(409, "conflict", "taken"));
  expect(other).not.toContain(t("orgChange.decide.openInInbox"));
});

test("org-chrome toggle gates document kind label", async () => {
  const offHtml = await render(routed);
  expect(offHtml).not.toContain(t("orgChange.docType", { kind: t("enum.orgChangeKind.REORG") }));

  toggleState.orgChrome = true;
  const onHtml = await render(routed);
  expect(onHtml).toContain(t("orgChange.docType", { kind: t("enum.orgChangeKind.REORG") }));
});

// A dissolution that moves three of its four people: one is left, so it cannot be submitted yet.
const site = { kind: "SITE" as const, parentId: undefined, headcount: 0 };
const orgUnits = [
  { ...site, id: "plant", name: "North plant" },
  { id: "stores", name: "Stores", kind: "TEAM" as const, parentId: "plant", headcount: 4 },
  { id: "dispatch", name: "Dispatch", kind: "TEAM" as const, parentId: "plant", headcount: 5 },
] as unknown as components["schemas"]["OrgUnitHead"][];
const blocked: Detail = {
  ...written, id: "blocked-draft", code: "OC-2026-0003", kind: "DISSOLVE", status: "DRAFT", draftedBy: "drafter", effectiveDate: "2099-12-01",
  target: { kind: "ORG_UNIT", ref: "stores", label: "Stores" },
  proposal: [
    { op: "REASSIGN_ORG_UNIT", fromOrgUnit: "stores", toOrgUnit: "dispatch", scope: { company: "co" }, employeeIds: ["p1", "p2", "p3"] },
    { op: "DISSOLVE_ORG_UNIT", orgUnitId: "stores" },
  ],
  preflight: {
    computedAt: "2026-12-01T00:10:00Z", headcount: 4, dependents: 1,
    blockers: [{ code: "ORG_UNIT_ACTIVE_MEMBERS", label: "People are left", count: 1 }],
    warnings: [{ code: "FREEZE_WINDOW_REVIEW", label: "Overlaps a pay close" }],
    passed: ["ORG_UNIT_ACTIVE_CHILDREN", "CHANGE_REHEARSED", "A_LATER_CHECK"],
    effects: [{ code: "ACCESS_SCOPE", count: 2 }, { code: "INSURANCE_WORKPLACE", count: 0 }, { code: "A_LATER_EFFECT", count: 1 }],
  } as unknown as Detail["preflight"],
};
const inOrder = (html: string, ...parts: string[]) => {
  const at = parts.map((part) => html.indexOf(part));
  expect(at, parts.join(" < ")).not.toContain(-1);
  expect(at).toEqual([...at].sort((a, b) => a - b));
};
const pane = (html: string, name: string) => html.slice(html.indexOf(`aria-label="${name}"`));

test("a draft is decided from the right: what blocks it with its fix, then what to check, then submit, then what to open", async () => {
  viewer.canDraft = true;
  viewer.me = "drafter";
  const right = pane(await render(blocked, [], orgUnits), t("orgChange.next.title"));
  inOrder(right,
    t("orgChange.preflight"), "People are left", t("orgChange.preflight.fix.members", { count: 1 }), "Overlaps a pay close",
    t("orgChange.submit.blocked", { count: 1 }), t("orgChange.cancel"), t("orgChange.related"), "North plant › Dispatch");
  const related = right.slice(right.indexOf(t("orgChange.related")));
  expect(related.match(/<a /g)).toHaveLength(2);
  expect(related.match(/target="_blank"/g)).toHaveLength(2);
});

// The check's answer changes the height above the links: until it lands they are not drawn, so none moves under the pointer.
test("a draft still being checked draws no links that its answer would move", async () => {
  viewer.canDraft = true;
  viewer.me = "drafter";
  viewer.settling = true;
  expect(await render(blocked, [], orgUnits)).not.toContain(t("orgChange.related"));
  viewer.settling = false;
  expect(await render(blocked, [], orgUnits)).toContain(t("orgChange.related"));
});

test("the record holds its submit while the check runs again", async () => {
  viewer.canDraft = true;
  viewer.me = "drafter";
  const clear = { ...blocked, id: "clear", preflight: { ...blocked.preflight!, blockers: [], warnings: [] } };
  const submit = async () => (await render(clear, [], orgUnits)).match(/<button[^>]*type="submit"[^>]*>/)![0];
  expect(await submit()).not.toContain("disabled");
  viewer.checking = true;
  expect(await submit()).toContain("disabled");
});

test("when the units cannot be read the document says so and offers a retry, never an id for a name", async () => {
  const ids = JSON.parse(JSON.stringify(blocked).replaceAll('"stores"', '"0a1b2c3d-0000-4000-8000-000000000001"')) as Detail;
  const html = await render(ids, [], "failed");
  expect(pane(html, t("orgChange.proposal")).split("</section>")[0]).toContain(t("common.retry"));
  expect(html.replace(/<[^>]+>/g, " ")).not.toContain("0a1b2c3d");
});

test("a change written early in the day is dated by that day in the business calendar", async () => {
  const html = await render({ ...written, createdAt: "2026-12-09T23:30:00Z" });
  expect(html.slice(html.indexOf(t("orgChange.field.writtenOn")))).toContain(fmtDate("2026-12-10"));
  expect(html).not.toContain(fmtDate("2026-12-09"));
});

test("the document reads as it will be: both trees, the transfers with those who have nowhere to go, then why", async () => {
  viewer.canDraft = true;
  viewer.me = "drafter";
  const html = await render(blocked, [], orgUnits);
  inOrder(html, `1. ${t("orgChange.proposal")}`, `2. ${t("orgChange.transfers")}`, `3. ${t("orgChange.reason")}`, written.reason);
  const rows = [...pane(html, t("orgChange.transfers")).split("</table>")[0]!.matchAll(/<tr.*?<\/tr>/g)].map(([row]) => row.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim());
  expect(rows.slice(1)).toEqual([
    `${t("orgChange.transfers.people", { unit: "Stores", count: 3 })} North plant › Stores North plant › Dispatch ${t("approvals.related.roster")}`,
    `${t("orgChange.transfers.people", { unit: "Stores", count: 1 })} North plant › Stores ${t("orgChange.transfers.stuck")} ${t("approvals.related.roster")}`,
  ]);
  // Once applied, today's units already hold the result: the change is told in words, never replayed on top of it.
  const done = await render({ ...blocked, id: "done", status: "APPLIED", preflight: undefined }, [], orgUnits);
  expect(done).not.toContain(t("orgChange.transfers"));
  expect(done).toContain("Dispatch");
});

test("the people a dissolution leaves behind are told in red in the tree, and the fix for a date stands once", async () => {
  viewer.canDraft = true;
  viewer.me = "drafter";
  const html = await render(blocked, [], orgUnits);
  const row = html.split(`>${t("orgChange.after")}</caption>`)[1]!.match(/<tr data-id="[^"]*stores".*?<\/tr>/s)![0];
  expect(row).toMatch(new RegExp(`chip--danger[^>]*>${t("orgChange.transfers.stuck")}<`));
  expect(row).not.toContain("chip--warn");
  expect(html.split(`>${t("orgChange.edit")}<`)).toHaveLength(2);
  expect(html).not.toContain("KST");
});

test("the steps are numbered and the first is the state's own word", async () => {
  const html = await render({ ...blocked, preflight: undefined }, [], orgUnits);
  const steps = [...html.slice(html.indexOf('class="rail-steps"')).split("</ol>")[0]!.matchAll(/<li[^>]*>(.*?)<\/li>/g)].map(([, x]) => x);
  expect(steps[0]).toBe(`1 ${t("enum.orgChangeStatus.DRAFT")}`);
  expect(steps[1]).toBe(`2 ${t("orgChange.rail.scheduled", { date: fmtDate("2099-12-01") })}`);
});

test("the approval line names whose turn it is and until when", async () => {
  const html = await render({ ...routed, id: "assigned", approvalSteps: [{ ...routed.approvalSteps[0]!, assignedUserName: "Synthetic approver", dueAt: "2099-12-01T00:00:00Z" }] });
  const who = t("orgChange.chain.decidedBy", { role: t("enum.approvalRole.hr"), name: "Synthetic approver" });
  expect(html).toContain(who);
  expect(html).toContain(t("orgChange.turn", { role: who }));
  expect(html).toContain(t("orgChange.until", { date: fmtDate("2099-12-01") }));
  expect(html).not.toContain(t("orgChange.turn.who"));
  expect(await render(routed)).toContain(t("orgChange.turn.who"));
  const decided = await render({ ...routed, id: "decided", status: "APPLIED", approvalSteps: [{ ...routed.approvalSteps[0]!, decision: "APPROVED", decidedByName: "Synthetic approver", decidedAt: "2026-11-10T05:00:00Z" }] });
  expect(decided).toContain(t("orgChange.chain.APPROVED", { at: `${fmtDate("2026-11-10")} 14:00` }));
  const delegated = await render({ ...routed, id: "delegated", approvalSteps: [{ ...routed.approvalSteps[0]!, assignedUserName: "Synthetic approver", assignedDelegateName: "Kim Dongsu" }] });
  const both = t("orgChange.chain.decidedBy", { role: t("enum.approvalRole.hr"), name: t("orgChange.delegate", { name: "Kim Dongsu", for: "Synthetic approver" }) });
  expect(delegated).toContain(`<strong>${both}</strong>`);
  expect(delegated).toContain(t("orgChange.turn", { role: both }));
});

const rowsOf = (html: string, table: string) => [...pane(html, table).split("</table>")[0]!.matchAll(/<tr.*?<\/tr>/g)].slice(1).map(([row]) => row.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim());

test("the people who block it are named with their numbers and open their records; the rest are only counted", async () => {
  viewer.canDraft = true;
  viewer.me = "drafter";
  const people = [{ employeeId: "p4", name: "Synthetic Lee", employeeNumber: "11208" }, { employeeId: "p5", name: "Synthetic Ha" }];
  const html = await render({ ...blocked, id: "named", preflight: { ...blocked.preflight!, blockers: [{ ...blocked.preflight!.blockers[0]!, count: 3, people }] } }, [], orgUnits);
  const named = `Synthetic Lee 11208 · Synthetic Ha · ${t("orgChange.preflight.people.more", { count: 1 })}`;
  expect(rowsOf(html, t("orgChange.transfers")).at(-1)).toContain(named);
  const banner = pane(html, t("orgChange.next.title"));
  expect(banner.replace(/<[^>]+>/g, "")).toContain(named);
  for (const p of people) expect(html.split(`href="/people/${p.employeeId}"`)).toHaveLength(3);
});

test("a warning to confirm is said once: as a tick to whoever submits, as a warning to anyone else", async () => {
  viewer.me = "drafter";
  for (const canDraft of [true, false]) {
    viewer.canDraft = canDraft;
    const html = await render({ ...blocked, id: `asked-${canDraft}`, preflight: { ...blocked.preflight!, warnings: [{ code: "ACCESS_ENDS", label: "Access ends", count: 2, acknowledge: true }] } }, [], orgUnits);
    expect(html.split(t("orgChange.preflight.code.ACCESS_ENDS", { count: 2 }))).toHaveLength(2);
    expect(html.includes('type="checkbox"')).toBe(canDraft);
  }
});

test("the checks that ran clear and what the change alters are listed by what the server ran, and nothing it does not know", async () => {
  viewer.canDraft = true;
  viewer.me = "drafter";
  const html = await render(blocked, [], orgUnits);
  const passed = ["ORG_UNIT_ACTIVE_CHILDREN", "CHANGE_REHEARSED"] as const;
  expect(html).toContain(t("orgChange.preflight.passed", { count: 2 }));
  expect(html).toContain(passed.map((code) => t(`orgChange.preflight.passed.${code}`)).join(" · "));
  const effects = [
    `${t("orgChange.effects.ACCESS_SCOPE")} ${t("orgChange.effects.ACCESS_SCOPE.count", { count: 2 })} ${t("orgChange.effects.changed")}`,
    `${t("orgChange.effects.INSURANCE_WORKPLACE")} ${t("orgPropose.diff.count", { count: 0 })} ${t("orgChange.effects.same")}`,
  ];
  expect(rowsOf(html, t("orgChange.effects"))).toEqual(effects);
  expect(html).not.toContain("A_LATER");
  // Whoever approves it reads what it alters from the check it was submitted with.
  viewer.me = "approver";
  const submitted = await render({ ...routed, id: "submitted", preflight: blocked.preflight }, [], orgUnits);
  expect(rowsOf(submitted, t("orgChange.effects"))).toEqual(effects);
});

test("a draft shows the line it would go through, in order, from its drafter", async () => {
  viewer.canDraft = true;
  viewer.me = "drafter";
  const html = await render({ ...blocked, id: "planned", plannedSteps: [
    { stepOrder: 1, roleKey: "org_unit_head", assignedUserName: "Synthetic Head", dueAt: "2099-12-04T00:00:00Z" },
    { stepOrder: 2, roleKey: "hr", dueAt: "2099-12-09T00:00:00Z" },
  ] }, [], orgUnits);
  inOrder(pane(html, t("orgChange.chain.planned")), "Synthetic HR", t("orgChange.chain.decidedBy", { role: t("enum.approvalRole.org_unit_head"), name: "Synthetic Head" }),
    t("orgChange.until", { date: fmtDate("2099-12-04") }), t("enum.approvalRole.hr"), t("orgChange.history"));
  expect(await render(blocked, [], orgUnits)).not.toContain(t("orgChange.chain.planned"));
});
