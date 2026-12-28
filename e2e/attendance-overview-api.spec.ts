// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { go, kstDate, registerEmployee } from "./flows";
import { apiOf, bearerOf } from "./helpers/api";
import { startOperations, tenantInSetup } from "./setup-flows";
import { addDepartments } from "./structure-flows";

test("attendance issue aggregates and keysets describe the authorized scope", { tag: ["@hr", "@regression"] }, async ({ browser }) => {
  const { admin, exec } = await tenantInSetup(browser, "attoverview", "근태확인주식회사", false, "본사", "none");
  await go(admin, "/org");
  await addDepartments(admin, "본사", ["인사부"]);
  const bearer = bearerOf(admin);
  const previousMonth = new Date(`${kstDate().slice(0, 7)}-01T00:00:00Z`);
  previousMonth.setUTCDate(0);
  const date = previousMonth.toISOString().slice(0, 10);
  const first = `${date.slice(0, 7)}-01`;
  for (const [name, number] of [["윤하준", "O-0001"], ["황정우", "O-0002"], ["송재원", "O-0003"]]) {
    await registerEmployee(admin, { name: name!, number: number!, hired: first });
  }
  const api = apiOf(admin, bearer);
  await expect.poll(bearer).not.toBe("");
  const path = `/attendance/days?date=${date}&mark=NO_SCHEDULE&limit=1`;
  // While the company sets itself up nothing is missing yet; who has no schedule is counted all the same.
  const before = await (await api(path)).json();
  expect([before.ledger.people, before.ledger.no_schedule, before.issue_groups]).toEqual([3, 3, []]);
  // It operates, and its records begin with the month: from its first day every day without a schedule is short of one.
  await startOperations(admin);
  const people = (await (await api("/employees?limit=10")).json()) as { items: { id: string; name: string }[] };
  const recorded = await api("/attendance/entries", "POST", {
    cells: [{ employee_id: people.items.find(p => p.name === "윤하준")!.id, work_date: first, value: "9-18" }],
    source: "MANUAL", evidence: { kind: "PAPER_SHEET" },
  }, { "Idempotency-Key": `overview-${crypto.randomUUID()}` });
  expect(recorded.status(), await recorded.text()).toBe(201);
  const seen = new Set<string>();
  let cursor: string | null = null;
  do {
    const response = await api(`${path}${cursor ? `&cursor=${cursor}` : ""}`);
    expect(response.status()).toBe(200);
    const board = await response.json();
    expect(board.ledger.people).toBe(3);
    expect(board.issue_groups).toEqual([{ kind: "NO_SCHEDULE", count: 3, earliest_date: first }]);
    const rows = board.groups.flatMap((g: { rows: { employee_id: string }[] }) => g.rows);
    expect(rows).toHaveLength(1);
    expect(seen.has(rows[0].employee_id)).toBe(false);
    seen.add(rows[0].employee_id);
    cursor = board.next_cursor;
  } while (cursor);
  expect(seen.size).toBe(3);
  const person = [...seen][0]!;
  for (const invalidPath of [
    `/attendance/days?date=${date}&limit=0`,
    `/attendance/days?date=${date}&limit=201`,
    `/attendance/month?month=${date.slice(0, 7)}&limit=0`,
    `/attendance/month?month=${date.slice(0, 7)}&limit=201`,
  ]) {
    const invalidLimit = await api(invalidPath);
    expect(invalidLimit.status()).toBe(400);
    expect((await invalidLimit.json()).error.code).toBe("invalid_query");
  }
  const monthPath = `/attendance/month?month=${date.slice(0, 7)}&limit=3`;
  expect((await api(monthPath)).status()).toBe(200);
  const personPath = `/attendance/people/${person}/month?month=${date.slice(0, 7)}`;
  const personMonth = await api(personPath);
  expect(personMonth.status()).toBe(200);
  expect((await personMonth.json()).days.every((day: { intervals?: unknown[] }) => Array.isArray(day.intervals))).toBe(true);
  const empty = await api(`/attendance/days?date=${date}&mark=MISSING_OUT`);
  expect(empty.status()).toBe(200);
  const board = await empty.json();
  expect(board.groups).toEqual([]);
  expect(board.issue_groups).toEqual([{ kind: "NO_SCHEDULE", count: 3, earliest_date: first }]);
  const invalid = await api(`/attendance/days?date=${date}&mark=UNKNOWN`);
  expect(invalid.status()).toBe(400);
  expect((await invalid.json()).error.code).toBe("invalid_query");

  const restrictedBearer = bearerOf(exec);
  await go(exec, "/account");
  await expect.poll(restrictedBearer).not.toBe("");
  const restricted = apiOf(exec, restrictedBearer);
  for (const refusedPath of [path, monthPath, personPath]) {
    const refused = await restricted(refusedPath);
    expect(refused.status()).toBe(403);
    const denial = await refused.json();
    expect(denial.error.code).toBe("forbidden");
    expect(denial).not.toHaveProperty("issue_groups");
    expect(denial).not.toHaveProperty("ledger");
    expect(denial).not.toHaveProperty("rows");
    expect(denial).not.toHaveProperty("days");
  }
});
