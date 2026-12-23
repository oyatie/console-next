// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import { go } from "../flows";
import { expect, test } from "./fixture";
import { approveOrgChangeStep, expectBlind, journey } from "./journey";
import type { World } from "./world-types";

// Persona B, the local administrator of one workplace (about 20 people), on their hot paths, measured and captured
// like persona A's, and every way a person might reach data outside the workplace through the screens: a guessed
// address, the search, and the links their inbox and notifications carry. Each of those must show nothing of it.

test.beforeAll(() => loadCatalog("ko"));

/** What B must never see on a screen: the names and numbers of everyone outside the workplace, and the other places. */
function outside(world: World) {
  const mine = world.scopes.B.workplace;
  return [
    ...world.people.filter((p) => p.workplace !== mine).flatMap((p) => [p.name, p.number]),
    ...world.workplaces.filter((w) => w.id !== mine).map((w) => w.name),
    ...world.units.filter((u) => u.workplace !== mine).map((u) => u.name),
    ...world.entities.filter((e) => e.id !== world.workplaces.find((w) => w.id === mine)!.entity).map((e) => e.name),
  ];
}

test("B reads their own people list", { tag: "@persona" }, async ({ world, as }) => {
  const b = await as("B");
  const mine = world.people.filter((p) => p.workplace === world.scopes.B.workplace);
  const j = journey(b, "B", "people-list");
  await j.step("the people list", () => j.open("/people"));
  await expect(b.getByText(t("people.index.total", { total: mine.length }), { exact: true })).toBeVisible();
  await expectBlind(b, outside(world), "B's people list");
  await j.done();
});

test("B edits a field on a colleague's record", { tag: "@persona" }, async ({ world, as }) => {
  const b = await as("B");
  const colleague = world.people.find((p) => p.workplace === world.scopes.B.workplace && p.id !== world.self.B)!;
  const j = journey(b, "B", "record-edit");
  await j.step("the colleague's record", () => j.open(`/people/${colleague.id}`), null);
  await j.step("change the personal email", async () => {
    const field = t("empCard.f.personalEmail");
    const edit = b.getByRole("button", { name: t("uiRecord.markOf", { field, mark: t("uiRecord.edit") }) });
    if (!(await edit.isVisible({ timeout: 5_000 }).catch(() => false))) return j.missing(`edit ${field} in place`);
    await j.click(edit);
    const box = b.getByRole("textbox", { name: field });
    await box.fill(`${colleague.number.toLowerCase()}@persona.example`);
    const saved = b.waitForResponse((r) => r.request().method() !== "GET" && r.url().includes(`/employees/${colleague.id}`));
    await j.press(box, "Enter");
    expect((await saved).status()).toBeLessThan(300);
  }, null);
  await expectBlind(b, outside(world), "B's colleague record");
  await j.done();
});

test("B reads the attendance month of their workplace", { tag: "@persona" }, async ({ world, as }) => {
  const b = await as("B");
  const j = journey(b, "B", "attendance");
  await j.step("the month grid", () => j.open(`/attendance?month=${world.attendanceMonth}`));
  await expectBlind(b, outside(world), "B's attendance month");
  await j.step("the close board", () => j.open(`/attendance?tab=close&month=${world.attendanceMonth}`));
  await expectBlind(b, outside(world), "B's attendance close board");
  await j.done();
});

test("B decides an approval about their workplace", { tag: "@persona" }, async ({ world, as }) => {
  const b = await as("B");
  const j = journey(b, "B", "approval");
  await j.step("pending approvals", () => j.open("/approvals?box=pending"), null);
  await expectBlind(b, outside(world), "B's approvals");
  const change = world.records.approvals?.find((r) => r.workplace === world.scopes.B.workplace);
  if (!change) j.missing(`an approval about B's workplace (seed: ${world.seeded.join("; ")})`);
  else {
    await j.step("the approval document", () => j.open(`/approvals/org_change:${change.id}`), null);
    await j.step("approve the step", async () => {
      await j.open(`/org/changes/${change.id}`);
      const outcome = await approveOrgChangeStep(b, (l) => j.click(l));
      if (outcome === "not offered") j.missing("approve this step (B holds no step of its route)");
      else if (outcome !== "approved") j.missing(`approve offered, then ${outcome}`);
    }, null);
  }
  await j.done();
});

test("B reaches nothing outside the workplace by address, search or notification links", { tag: ["@persona", "@negative"] }, async ({ world, as }) => {
  const b = await as("B");
  const hidden = outside(world);
  const mine = world.scopes.B.workplace;
  const target = world.people.find((p) => p.workplace !== mine && world.workplaces.find((w) => w.id === p.workplace)!.entity === world.workplaces.find((w) => w.id === mine)!.entity)!;
  const elsewhere = world.records.approvals?.find((r) => r.workplace !== mine);
  const otherRun = world.payroll.runs.find((r) => r.entity !== world.workplaces.find((w) => w.id === mine)!.entity);
  const j = journey(b, "B", "out-of-scope");
  // In-app navigation, as a pasted address followed by the app's router would land: a reload per guess would spend the
  // session refresh the server rate-limits. A screen that never settles is still judged on what it shows.
  const visit = (path: string) => go(b, path, true).catch(() => undefined);
  const guesses = [
    `/people/${target.id}`, `/people/${target.id}/identifiers`, `/payroll/employees/${target.id}?period=${world.month}`,
    `/attendance?person=${target.id}&month=${world.attendanceMonth}`, `/org/entities/${world.entities.find((e) => e.id !== world.workplaces.find((w) => w.id === mine)!.entity)!.id}`,
    ...(elsewhere ? [`/approvals/org_change:${elsewhere.id}`, `/org/changes/${elsewhere.id}`] : []),
    ...(otherRun ? [`/payroll/runs/${otherRun.id}`] : []),
  ];
  for (const path of guesses) {
    await j.step(`guess ${path}`, () => visit(path), null);
    await expectBlind(b, hidden, `B at ${path}`);
  }
  await j.step("search for someone outside", async () => {
    const search = b.getByRole("searchbox").or(b.getByRole("combobox", { name: t("shell.searchHint") })).or(b.getByPlaceholder(t("shell.searchHint"))).first();
    if (!(await search.isVisible({ timeout: 5_000 }).catch(() => false))) return j.missing("a search in the top bar");
    await j.click(search);
    const answered = b.waitForResponse((r) => r.request().method() === "GET" && /search=|q=/.test(r.url()), { timeout: 10_000 }).catch(() => null);
    await search.fill(target.name);
    await answered;
  }, null);
  await expectBlind(b, hidden, "B's search for an out-of-scope name");
  for (const path of ["/inbox", "/inbox?tab=reference", "/notifications"]) {
    await j.step(`links from ${path}`, () => visit(path), null);
    await expectBlind(b, hidden, `B at ${path}`);
    // Every in-app link the inbox or the notifications carry, followed: none may open someone outside.
    const links = await b.getByRole("main").getByRole("link").evaluateAll((as) => as.map((a) => (a as HTMLAnchorElement).getAttribute("href") ?? "").filter((h) => h.startsWith("/")));
    for (const href of [...new Set(links)].slice(0, 20)) {
      await visit(href);
      await expectBlind(b, hidden, `B following ${href} from ${path}`);
    }
  }
  await j.done();
});
