// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type APIResponse, type Page } from "@playwright/test";
import { kstDate } from "../flows";
import { apiOf, bearerOf } from "../helpers/api";
import type { World } from "./world-types";

// The operating month the audit reads, seeded on top of the core world: pending approvals in and out of persona B's
// scope, a pay group and a regular run per legal entity with every person's contract wage, and the previous month's
// attendance. Each step is recorded in `world.seeded` as reached or failed (status and answer), never thrown: the
// scope suite runs on whatever was reached, and the journeys name what they could not find.

type Api = ReturnType<typeof apiOf>;

/** Load-shedding answers retried while the world is seeded (reported in `world.seeded`). */
export const sheddingRetries = { count: 0 };

/**
 * A seed call, sent again while the server sheds load (503) or rate-limits (429), with backoff: in the seed a 503 is
 * the host's load, not what the audit tests. Any other answer, or the sixth, is returned. The same headers go each
 * time, so a write's Idempotency-Key makes a repeat that landed the first time a no-op.
 */
export async function retried(send: () => Promise<APIResponse>) {
  for (let attempt = 1; ; attempt++) {
    const response = await send();
    if (![429, 503].includes(response.status()) || attempt === 6) return response;
    sheddingRetries.count++;
    await response.dispose();
    await new Promise((r) => setTimeout(r, Math.min(15_000, 1_000 * 2 ** attempt)));
  }
}


/** Runs every step; `world` gains the ids each step made and one line per step in `world.seeded`. */
export async function seedOperations(owner: Page, world: World, maker: string, groupAdmin: Page) {
  const token = bearerOf(owner);
  await owner.reload();
  await expect.poll(token).not.toBe("");
  const api = apiOf(owner, token);
  for (const [name, step] of [["approvals", approvals], ["payroll", payroll], ["attendance", attendance]] as const) {
    try {
      await step(api, world, maker, groupAdmin);
      world.seeded.push(`${name}: reached`);
    } catch (error) {
      world.seeded.push(`${name}: failed: ${String((error as Error).message).slice(0, 400)}`);
    }
  }
}

async function call<T>(api: Api, path: string, method = "GET", body?: object, headers: Record<string, string> = {}) {
  const sent = method === "GET" ? headers : { "Idempotency-Key": crypto.randomUUID(), ...headers };
  const response = await retried(() => api(path, method, body, sent));
  const text = await response.text();
  if (!response.ok()) throw new Error(`${method} ${path} → ${response.status()}: ${text.slice(0, 300)}`);
  return (text ? JSON.parse(text) : null) as T;
}

/**
 * Org changes routed for approval: a new department proposed under persona B's own department and one under a
 * department of another legal entity. B's approval boxes, inbox and notifications must hold the first, never the second.
 */
async function approvals(api: Api, world: World) {
  await call(api, "/settings/approval.policy.org_structure", "POST", { value: "route", reason_code: "POLICY_REVIEW" });
  const own = world.units.find((u) => u.id === world.scopes.Bdept.unit)!;
  const elsewhere = world.units.find((u) => world.workplaces.find((w) => w.id === u.workplace)!.entity !== world.workplaces.find((w) => w.id === world.scopes.B.workplace)!.entity)!;
  world.records.approvals = [];
  for (const unit of [own, elsewhere]) {
    const name = `${unit.name} Projects`;
    const draft = await call<{ id: string }>(api, "/org-changes", "POST", {
      kind: "REORG", target: { kind: "ORG_UNIT", ref: unit.id, label: name }, effectiveDate: kstDate(14), reason: "Persona audit: a new projects department",
      proposal: [{ op: "CREATE_ORG_UNIT", kind: "DEPARTMENT", parentId: unit.id, name }],
    });
    await call(api, `/org-changes/${draft.id}/submit`, "POST");
    world.records.approvals.push({ id: draft.id, workplace: unit.workplace, name });
  }
}

/** One pay group per legal entity, a monthly contract wage for everyone, and each group's next regular run. */
async function payroll(api: Api, world: World) {
  const groups = await call<{ legal_entities: { id: string }[] }>(api, "/payroll/pay-groups");
  const groupOf = new Map<string, string>();
  for (const entity of world.entities) {
    if (!groups.legal_entities.some((e) => e.id === entity.id)) throw new Error(`${entity.name}: not offered for a pay group`);
    const group = await call<{ id: string }>(api, "/payroll/pay-groups", "POST", {
      legal_entity_id: entity.id, name: `${entity.name} monthly`,
      pay_date_rule: { day: "LAST_DAY", month_offset: 0, non_business_day: "PREVIOUS" },
      base_period: { start_day: "FIRST", month_offset: 0 }, variable_period: { start_day: 16, month_offset: -1 },
      proration: "CALENDAR_DAYS", channel: "ATTESTATION_ONLY", sensitive: false, pay_basis_allowed: ["MONTHLY"],
    });
    groupOf.set(entity.id, group.id);
  }
  // Four at a time: a wider burst outruns the server's small connection pool and is shed with 503.
  const people = [...world.people];
  await Promise.all(Array.from({ length: 4 }, async () => {
    for (let person = people.shift(); person; person = people.shift()) {
      await call(api, `/payroll/employees/${person.id}/contract-wages`, "POST", {
        effective_from: "2026-01-01", wage_kind: "MONTHLY", amount_won: 2_800_000 + (Number(person.number.slice(2)) % 40) * 25_000,
        monthly_standard_hours: 209, source_note: "Synthetic persona audit contract",
      }, { "Idempotency-Key": person.id });
    }
  }));
  world.payroll.runs = [];
  for (const [entity, group] of groupOf) {
    const run = await call<{ id: string; attribution_month: string }>(api, "/payroll/runs", "POST", { pay_group_id: group, kind: "REGULAR" });
    world.payroll.runs.push({ id: run.id, entity });
    world.month = run.attribution_month;
  }
}

/**
 * The office week for every legal entity from January, then "as planned" on every weekday of the previous month for
 * everyone. The month stays open: closing it is persona A's journey.
 */
async function attendance(api: Api, world: World, maker: string, groupAdmin: Page) {
  const shift = { start: 540, end: 1080, breaks: [{ start: 720, end: 780 }] };
  const pattern = await call<{ id: string }>(api, "/attendance/patterns", "POST", {
    name: "Persona office week", kind: "WEEKLY",
    days: [...Array.from({ length: 5 }, () => ({ kind: "WORK", shift })), { kind: "REST_DAY" }, { kind: "WEEKLY_HOLIDAY" }],
  });
  await call(api, "/attendance/schedule/layers", "POST", {
    targets: world.entities.map((e) => ({ scope_kind: "LEGAL_ENTITY", scope_id: e.id })), pattern_id: pattern.id, effective_from: "2026-01-01", reason: "STANDARD",
  });
  const [year, month] = world.attendanceMonth.split("-").map(Number) as [number, number];
  const days = Array.from({ length: new Date(Date.UTC(year, month, 0)).getUTCDate() }, (_, i) => new Date(Date.UTC(year, month - 1, i + 1)))
    .filter((d) => d.getUTCDay() >= 1 && d.getUTCDay() <= 5).map((d) => d.toISOString().slice(0, 10));
  const entries = (employee_id: string) => days.map(work_date => ({ employee_id, work_date, value: "=" }));
  // The owner cannot enter their own time. The independent administrator
  // records just that person's days, so the normal own-row rule stays active.
  const adminToken = bearerOf(groupAdmin);
  await groupAdmin.reload();
  await expect.poll(adminToken).not.toBe("");
  await call(apiOf(groupAdmin, adminToken), "/attendance/entries", "POST", {
    cells: entries(maker), source: "MANUAL", evidence: { kind: "PAPER_SHEET" },
  });
  const cells = world.people.filter(p => p.id !== maker).flatMap(p => entries(p.id));
  // Keep each request comfortably within the deadline on a loaded test host. A timed-out
  // command can still be processing, so never retry with a different idempotency key.
  const batchSize = 500;
  for (let at = 0; at < cells.length; at += batchSize) {
    await call(api, "/attendance/entries", "POST", { cells: cells.slice(at, at + batchSize), source: "MANUAL", evidence: { kind: "PAPER_SHEET" } });
  }
}
