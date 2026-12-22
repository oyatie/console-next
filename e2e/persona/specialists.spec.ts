// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, sessionOf, test } from "./fixture";
import { expectBlind, journey } from "./journey";
import { specialists, type Specialist } from "./world-types";

const tasks: Record<Specialist, [string, string]> = {
  hr: ["/people", "/employees?limit=100"],
  manager: ["/people", "/employees?limit=100"],
  payroll: ["/payroll", "/payroll/runs"],
  approver: ["/approvals?box=pending", "/approvals?box=pending"],
  auditor: ["/audit", "/audit/attestation"],
  employee: ["/me/desk", "/me/action-inbox"],
};

for (const who of specialists) {
  test(who + " opens their work and cannot read payroll outside their grant", { tag: "@persona" }, async ({ world, as }) => {
    const page = await as(who);
    const { bearer } = await sessionOf(page);
    const read = (path: string) => page.request.get("/api/v1" + path, { headers: { authorization: bearer() } });
    const [route, path] = tasks[who];
    const j = journey(page, who, "workspace");
    const site = world.scopes.B.workplace;
    const foreign = world.people.filter(person => person.workplace !== site).map(person => person.number);
    await j.step("open workspace", async () => {
      await j.open(route);
      await expect(page.getByRole("main").first()).toBeVisible();
      expect(new URL(page.url()).pathname).toBe(route.split("?")[0]);
      const result = await read(path);
      expect(result.status()).toBe(200);
      const data = await result.json();
      if (who === "manager" || who === "hr") {
        const expected = world.people.filter(person => who === "manager" ? person.unit === world.scopes.Bdept.unit : person.workplace === site);
        expect(data.total).toBe(expected.length);
        expect(data.items.map((row: { id: string }) => row.id).sort()).toEqual(expected.map(person => person.id).sort());
      }
      if (who !== "auditor") await expectBlind(page, foreign, who);
    }, null);
    const entity = world.workplaces.find(place => place.id === site)!.entity;
    const outside = world.payroll.runs.find(run => run.entity !== entity);
    expect(outside, "seeded out-of-scope payroll run").toBeDefined();
    const denied = await read("/payroll/runs/" + outside!.id);
    expect([403, 404]).toContain(denied.status());
    expect(await denied.text()).not.toContain("employee_display_name");
    await j.done();
  });
}
