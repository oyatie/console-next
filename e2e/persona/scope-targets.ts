// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Kind } from "./scope";
import type { Control } from "./scope-controls";
import type { Person, World } from "./world-types";

export type Direction = "in" | "out-sibling" | "out-other";

/** Who and what is in and out of a persona's scope, as tokens for the leak scan and targets for each direction. */
export function scopeOf(world: World, who: "B" | "Bdept") {
  const workplace = world.workplaces.find((w) => w.id === world.scopes.B.workplace)!;
  const unit = world.units.find((u) => u.id === world.scopes.Bdept.unit)!;
  const inPerson = (p: Person) => (who === "B" ? p.workplace === workplace.id : p.unit === unit.id);
  const inPeople = world.people.filter(inPerson), outPeople = world.people.filter((p) => !inPerson(p));
  // The nodes above the scope (its legal entity, and for Bdept its workplace) may be named; everything beside it may not.
  const outWorkplaces = world.workplaces.filter((w) => w.id !== workplace.id);
  const outUnits = world.units.filter((u) => (who === "B" ? u.workplace !== workplace.id : u.id !== unit.id));
  const outEntities = world.entities.filter((e) => e.id !== workplace.entity);
  const sibling = (list: Person[]) => list.find((p) => (who === "B" ? world.workplaces.find((w) => w.id === p.workplace)?.entity === workplace.entity : p.workplace === workplace.id))!;
  const otherEntity = outPeople.find((p) => world.workplaces.find((w) => w.id === p.workplace)?.entity !== workplace.entity)!;
  const target = { "out-sibling": sibling(outPeople), "out-other": otherEntity };
  const placeOf = (p: Person) => world.workplaces.find((w) => w.id === p.workplace)!;
  const accountOf = (direction: Direction) => (direction === "in" ? world.accounts[who] : world.accounts.outside);
  const pick = (kind: Kind, direction: Direction): string | undefined => {
    // In scope: a colleague, not the persona's own record (that read is self-service, granted to anyone).
    const person = direction === "in" ? inPeople.find((p) => p.id !== world.self[who]) ?? inPeople[0]! : target[direction];
    switch (kind) {
      case "person": return person.id;
      case "number": return person.number;
      // Compound filters must name this person's actual workplace and unit.
      case "workplace": return direction === "in" ? workplace.id : placeOf(person).id;
      case "branch": return direction === "in" ? workplace.branch : placeOf(person).branch;
      case "entity": return direction === "in" ? workplace.entity : direction === "out-other" ? placeOf(person).entity : undefined;
      case "unit": return direction === "in" ? (who === "B" ? inPeople[0]!.unit : unit.id) : person.unit;
      case "account": return accountOf(direction);
    }
  };
  const outTokens: { value: string; label: string }[] = [
    ...outPeople.flatMap((p) => [{ value: p.id, label: `id:person ${p.number}` }, { value: p.number, label: `number:${p.number}` }, { value: p.name, label: `name:${p.number}` }]),
    ...outWorkplaces.flatMap((w) => [{ value: w.id, label: `id:workplace ${w.name}` }, { value: w.name, label: `workplace:${w.name}` }, { value: w.branch, label: `id:branch ${w.name}` }]),
    ...outUnits.flatMap((u) => [{ value: u.id, label: `id:unit ${u.name}` }, { value: u.name, label: `unit:${u.name}` }]),
    ...outEntities.flatMap((e) => [{ value: e.id, label: `id:entity ${e.name}` }, { value: e.name, label: `entity:${e.name}` }]),
    { value: world.accounts.outside, label: "id:account outside" },
  ];
  const inTokens = inPeople.flatMap((p) => [{ value: p.id, label: `in:${p.number}` }, { value: p.number, label: `in:${p.number}` }]);
  // Approvals the world routed: the one under Bdept's department is in both scopes, the other entity's is in neither.
  const approvals = world.records.approvals ?? [];
  const inApproval = approvals.find((r) => r.workplace === workplace.id), outApproval = approvals.find((r) => r.workplace !== workplace.id);
  if (outApproval?.name) outTokens.push({ value: outApproval.name, label: `pending unit:${outApproval.name}` }, { value: outApproval.id, label: "id:org change elsewhere" });
  const inRun = world.payroll.runs.find((r) => r.entity === workplace.entity), outRun = world.payroll.runs.find((r) => r.entity !== workplace.entity);
  const imports = world.records.imports ?? [];
  const holds = (r: { workplace: string }) => r.workplace.split(",");
  const mixedImport = imports.find((r) => holds(r).length > 1 && holds(r).includes(workplace.id)), outImport = imports.find((r) => !holds(r).includes(workplace.id));
  // Bdept's sibling department is at the same site. The foreign register needs
  // a populated workplace and a distinct branch in the same legal entity.
  const outPlace = outWorkplaces.find((w) => w.entity === workplace.entity && w.branch !== workplace.branch && outPeople.some((p) => p.workplace === w.id));
  if (!outPlace) throw new Error("The scope audit needs a second populated workplace and branch in the same entity");
  const register = (wp: string) => `/api/v1/statutory/worker-register/export?${new URLSearchParams({ workplace_id: wp, as_of: `${world.month}-01`, format: "xlsx", export_purpose: "INTERNAL_REVIEW" })}`;
  type Surface = { name: string; url?: string; out?: boolean; record?: boolean; missing?: string; control?: Control };
  const needs = (name: string, id: string | undefined, url: (id: string) => string, rest: Omit<Surface, "name" | "url" | "missing"> = {}): Surface =>
    id ? { name, url: url(id), ...rest } : { name, missing: `the world has none (seed: ${world.seeded.join("; ") || "not run"})` };
  const employees = inPeople.map(person => person.id);
  const surfaces: Surface[] = [
    { name: "roster list and total", url: "/api/v1/employees?limit=1000" },
    { name: "roster facets", url: "/api/v1/employees/facets" },
    { name: "roster search for an out-of-scope name", url: `/api/v1/employees?${new URLSearchParams({ search: target["out-sibling"].name })}` },
    { name: "directory search for an out-of-scope number", url: `/api/v1/directory/people?${new URLSearchParams({ search: target["out-other"].number })}` },
    { name: "to-do band", url: "/api/v1/me/action-inbox" },
    { name: "roster export", url: "/api/v1/employees/export.csv?export_purpose=INTERNAL_REVIEW" },
    { name: "worker register, own workplace", url: register(workplace.id).replace("/export?", "?") },
    { name: "worker register export, another workplace", url: register(outPlace.id), out: true },
    { name: "out-of-scope person by id", url: `/api/v1/employees/${target["out-sibling"].id}`, out: true, record: true },
    { name: "out-of-scope person in another entity by id", url: `/api/v1/employees/${target["out-other"].id}`, out: true, record: true },
    { name: "org chart", url: "/api/v1/org-structure", control: who === "Bdept" ? {
      kind: "department-chart", entity: workplace.entity, workplace: workplace.id, department: unit.id, count: inPeople.length,
    } : undefined },
    { name: "tenant access log", url: `/api/v1/access/access-log?period=${world.month}`, control: { kind: "tenant-log" } },
    { name: "own access log", url: "/api/v1/me/access-log" },
    { name: "notifications", url: "/api/v1/me/notifications", control: { kind: "notifications", admin: world.accounts.A, local: world.accounts[who] } },
    ...["pending", "upcoming", "requested", "reference", "completed"].map((box) => ({ name: `approvals: ${box}`, url: `/api/v1/approvals?box=${box}` })),
    needs("approval document in scope", inApproval?.id, (id) => `/api/v1/approvals/org_change:${id}`,
      { control: inApproval && { kind: "approval", id: inApproval.id, outside: false } }),
    needs("approval document of another entity", outApproval?.id, (id) => `/api/v1/approvals/org_change:${id}`,
      { control: outApproval && { kind: "approval", id: outApproval.id, outside: true } }),
    ...(inRun ? [{ name: "payroll list at the shared workplace", url: `/api/v1/payroll/runs?workplace_id=${workplace.id}`,
      control: { kind: "register-list" as const, run: inRun.id } }] : []),
    needs("payroll run of the scope's legal entity", inRun?.id, (id) => `/api/v1/payroll/runs/${id}?limit=500`, {
      control: { kind: "payroll", employees },
    }),
    needs("payroll run of another legal entity", outRun?.id, (id) => `/api/v1/payroll/runs/${id}`, { out: true, record: true }),
    needs("roster import run holding the scope and others", mixedImport?.id, (id) => `/api/v1/employee-import-runs/${id}`),
    needs("roster import run of another workplace only", outImport?.id, (id) => `/api/v1/employee-import-runs/${id}`, { out: true, record: true }),
    { name: "attendance month", url: `/api/v1/attendance/month?month=${world.attendanceMonth}&limit=200`,
      control: { kind: "attendance", employees } },
    { name: "out-of-scope person's attendance month", url: `/api/v1/attendance/people/${target["out-sibling"].id}/month?month=${world.attendanceMonth}`, out: true, record: true },
  ];
  if (who === "Bdept") {
    // The general number search can name a person with no sign-in. Use two
    // accounts A can actually find, in neighboring departments of one site.
    for (const subject of ["employee", "B"] as const) {
      const outside = subject === "B";
      const person = world.people.find(p => p.id === world.self[subject]);
      if (!person || person.workplace !== workplace.id || inPerson(person) === outside)
        throw new Error("The directory controls require a local colleague and a sibling account");
      surfaces.push({
        name: outside ? "directory sibling account" : "directory department colleague",
        url: `/api/v1/directory/people?${new URLSearchParams({ search: person.number })}`,
        control: { kind: "directory", account: world.accounts[subject], employee: person.id, outside },
      });
    }
  }
  return {
    inPeople, outTokens, inTokens, pick, surfaces,
    // A department sibling is in the same workplace. Only standalone site
    // filters use the other populated site. Compound filters stay coherent.
    foreignSite: { workplace: outPlace.id, branch: outPlace.branch },
    node: { workplace: who === "B" ? workplace.id : undefined, unit: who === "Bdept" ? unit.id : undefined, branch: who === "B" ? workplace.branch : undefined } as Record<"workplace" | "unit" | "branch", string | undefined>,
    searchTargets: [target["out-sibling"].name, target["out-sibling"].number, target["out-other"].number],
    numbers: new Set([target["out-sibling"].number, target["out-other"].number]),
    snapshot: [
      ...Object.values(target).flatMap((p) => [`/api/v1/employees/${p.id}`, `/api/v1/employees?workplace_id=${p.workplace}&limit=1000`]),
      "/api/v1/org-structure", "/api/v1/access/grants",
      ...world.payroll.runs.map((r) => `/api/v1/payroll/runs/${r.id}`),
    ],
  };
}
