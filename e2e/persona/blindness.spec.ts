// SPDX-License-Identifier: LicenseRef-Proprietary
import { randomUUID } from "node:crypto";
import ExcelJS from "exceljs";
import type { APIRequestContext, APIResponse } from "@playwright/test";
import { expect, sessionOf, test } from "./fixture";
import {
  aggregateSuspects, classifyOut, countMismatches, counts, deref, fieldKind, itemId, itemsOf, listOf, loadDoc, operations, paramValue, pathKind, relevant,
  READ_LIKE, bulkRows, sample, scanner, stable, type Kind, type Operation, type Verdict,
} from "./scope";
import type { Person, World } from "./world-types";

// Persona B (one workplace) and Bdept (one department inside it) hold the group's all-domain role over that node only.
// Every operation of the contract that touches people, org, payroll, attendance, approvals, audit or notifications is
// called as them: in-scope targets are answered, out-of-scope targets are refused (403 or 404) with nothing written,
// totals and facets equal persona A's numbers for the same filter, and no answer carries an out-of-scope person,
// workplace, department or legal entity. Any leak fails the test and is listed with the operation that leaked it.

const doc = loadDoc();
const OPS = operations(doc).filter(relevant);
/** Query filters that narrow a list to a node: B unfiltered must count what A counts with the filter on B's node. */
const NODE_FILTERS: Record<string, "workplace" | "unit" | "branch"> = { workplace_id: "workplace", org_unit_id: "unit", unit_id: "unit", branch_id: "branch" };
const SEARCH = new Set(["search", "q"]);
/** Answers ruled designed: they name people outside the scope on purpose, so what they carry is recorded, not failed. */
const ACCEPTED: Record<string, string> = {
  "GET /api/v1/access/granters": "names who can grant, so a scoped admin knows whom to ask",
  "GET /api/v1/me/access-log": "names who read the persona's own record, a data subject's right to know",
};

type Direction = "in" | "out-sibling" | "out-other";
type Row = {
  op: string; direction: Direction | "search" | "count" | "surface"; url: string; status: number; code: string | null;
  verdict: Verdict["verdict"]; why: string; target: "kind" | "harvested" | "none" | "random"; note?: string;
  /** Load-shedding retries this call took (503, 429, or no answer), and A's status where A's answer was the control. */
  retries?: number; a_status?: number;
};

for (const who of ["B", "Bdept"] as const) {
  test(`persona ${who} sees nothing outside their scope through any people, org, payroll, attendance, approval, audit or notification operation`, { tag: ["@persona", "@negative"] }, async ({ world, as, request }, info) => {
    test.setTimeout(3_600_000);
    const control = await sessionOf(await as("A"));
    const persona = await sessionOf(await as(who));
    const scope = scopeOf(world, who);
    const findOut = scanner(scope.outTokens);
    const findIn = scanner(scope.inTokens);
    const rows: Row[] = [], leaks: string[] = [], suspects: string[] = [];
    const send = sender(request);
    const asA = (url: string) => send(control, "GET", url);
    const asP = (method: string, url: string, data?: unknown) => send(persona, method, url, data);
    const ok = (status: number) => status >= 200 && status < 300;
    /** What an answer carries from outside the scope; an error's echo of the id it was asked about is not a leak. */
    const outOf = (answer: Answer) => (ok(answer.status) ? findOut(answer.text) : findOut(answer.text).filter((label) => !label.startsWith("id:")));
    const record = (row: Omit<Row, "code">, answer: Answer) => {
      rows.push({ ...row, code: codeOf(answer.text), note: answer.note ?? row.note, retries: answer.retries + (row.retries ?? 0) });
      if (row.verdict === "leak") leaks.push(`${row.op} [${row.direction}] ${row.url} → ${row.status}: ${row.why}`);
    };

    // Non-vacuity: the persona reaches its own people, exactly as many as the world put in its scope.
    const own = await asP("GET", "/api/v1/employees?limit=1");
    expect(own.status, "the persona's own roster read").toBe(200);
    expect((own.json as { total: number }).total, "the persona's roster total is its scope's headcount").toBe(scope.inPeople.length);
    expect((await asP("GET", `/api/v1/employees/${scope.inPeople[0]!.id}`)).status, "an in-scope person's record").toBe(200);

    // Ids for parameters of no known kind, read by A from the list above them and sorted by whose data they hold.
    const harvested = new Map<string, { in?: string; out?: string; mixed?: string }>();
    const harvest = async (list: string, template: string, name: string) => {
      if (!harvested.has(list)) {
        const found: { in?: string; out?: string; mixed?: string } = {};
        const listOp = OPS.find((o) => o.read && o.path === template);
        const query = listOp ? new URLSearchParams(requiredQuery(world, listOp)) : new URLSearchParams();
        const answer = await asA(query.size ? `${list}?${query}` : list);
        if (answer.status === 200) for (const item of itemsOf(answer.json)) {
          const id = itemId(item, name);
          if (!id) continue;
          const text = JSON.stringify(item), hasIn = findIn(text).length > 0, hasOut = findOut(text).length > 0;
          if (hasIn && hasOut) found.mixed ??= id;
          else if (hasIn) found.in ??= id;
          else if (hasOut) found.out ??= id;
        }
        harvested.set(list, found);
      }
      return harvested.get(list)!;
    };

    /**
     * The URL of `op` for one direction and whether a target was named in it; null when an out-of-scope direction has
     * no value for one of the path's parameters (nothing out of scope to ask for).
     */
    const urlFor = async (op: Operation, direction: Direction, read: boolean) => {
      let path = op.path, target: Row["target"] = "none";
      for (const param of op.path_params) {
        const kind = pathKind(op.path, param.name);
        let value: string | undefined;
        if (kind) {
          value = scope.pick(kind, direction);
          if (value) target = "kind";
        } else if (/(^|_)id$|Id$/.test(param.name)) {
          const list = listOf(path, op.path, param.name), template = listOf(op.path, op.path, param.name);
          const found = list && template && !list.includes("{") ? await harvest(list, template, param.name) : {};
          // A record holding both sides (a payroll run of the scope's entity) is read in scope: it must come back filtered.
          value = direction === "in" ? found.in ?? found.mixed : found.out;
          if (value && target === "none") target = "harvested";
        } else value = read ? readValue(world, param, op.path) : paramValue(doc, param);
        if (!value) {
          if (direction !== "in") return null;
          value = randomUUID();
          target = "random";
        }
        path = path.replace(`{${param.name}}`, encodeURIComponent(value));
      }
      const query = new URLSearchParams();
      for (const param of op.query) {
        const kind = fieldKind(param.name);
        const value = kind && (direction !== "in" || param.required) ? scope.pick(kind, direction) : undefined;
        if (value) {
          query.set(param.name, value);
          if (target === "none" && direction !== "in") target = "kind";
        } else if (param.required) query.set(param.name, read ? readValue(world, param, op.path) : paramValue(doc, param));
      }
      return { url: query.size ? `${path}?${query}` : path, target };
    };

    /** An in-scope read: whatever B is answered is scanned, and its counts are held against A's for the same URL. */
    const readIn = async (op: string, url: string, target: Row["target"], direction: Row["direction"] = "in") => {
      const answer = await asP("GET", url);
      const leaked = outOf(answer);
      const carries = `carries ${leaked.slice(0, 8).join(", ")}${leaked.length > 8 ? ` (+${leaked.length - 8})` : ""}`;
      const verdict: Verdict = leaked.length && ACCEPTED[op] ? { verdict: "pass", why: `accepted (${ACCEPTED[op]}): ${carries}` }
        : leaked.length ? { verdict: "leak", why: carries }
        : ok(answer.status) ? { verdict: "pass", why: "answered, nothing out of scope" }
        : { verdict: "inconclusive", why: answer.status === 403 ? "refused in scope" : `answered ${answer.status}` };
      record({ op, direction, url, status: answer.status, target, ...verdict }, answer);
      if (ok(answer.status) && target === "none" && answer.json) {
        const theirs = await asA(url);
        if (ok(theirs.status)) for (const s of aggregateSuspects(counts(answer.json), counts(theirs.json), scope.inPeople.length)) suspects.push(`${op} ${url}: ${s}`);
      }
      return answer;
    };
    /** An out-of-scope read, judged against A's answer to the same URL. */
    const readOut = async (op: string, url: string, target: Row["target"], self: boolean, direction: Row["direction"], filter = false) => {
      const [theirs, answer] = [await asA(url), await asP("GET", url)];
      const verdict = classifyOut({ status: theirs.status, body: theirs.json ?? theirs.text }, { status: answer.status, body: answer.json ?? answer.text, leaked: outOf(answer) }, self, filter);
      record({ op, direction, url, status: answer.status, target, ...verdict, a_status: theirs.status, retries: theirs.retries }, answer);
      return { answer, theirs, verdict };
    };

    // 1. Every read in the areas: in scope, then each out-of-scope target; searches; counts against A's filtered numbers.
    for (const op of OPS.filter((o) => o.read && !o.stream)) {
      for (const direction of ["in", "out-sibling", "out-other"] as const) {
        const built = await urlFor(op, direction, true);
        if (!built || (direction !== "in" && built.target === "none")) continue;
        if (direction === "in") {
          await readIn(op.key, built.url, built.target);
          continue;
        }
        const filtered = op.query.filter((p) => NODE_FILTERS[p.name] && built.url.includes(`${p.name}=`));
        const self = op.path.endsWith("}") && op.path_params.length > 0 && built.target !== "none";
        const { answer, theirs } = await readOut(op.key, built.url, built.target, self, direction, !self && filtered.length > 0);
        if (filtered.length && ok(answer.status) && ok(theirs.status)) {
          // B counting exactly what A counts for another node is that node's count; a filter B ignores is not a leak.
          const mine = counts(answer.json), a = counts(theirs.json);
          const totals = Object.entries(mine).filter(([key, n]) => /(^|\.)total$/.test(key) && n > 0 && a[key] === n);
          if (totals.length) leaks.push(`${op.key} [${direction}] ${built.url}: counts an out-of-scope node (${totals.map(([k, n]) => `${k}=${n}`).join(", ")})`);
        }
      }
      if (!op.path.includes("{")) for (const param of op.query.filter((p) => SEARCH.has(p.name))) {
        for (const term of scope.searchTargets) {
          const url = `${op.path}?${new URLSearchParams({ ...requiredQuery(world, op), [param.name]: term })}`;
          const answer = await readIn(op.key, url, "kind", "search");
          const total = (answer.json as { total?: number } | null)?.total;
          // A name search may match in-scope people by one word of the name; a number is unique, so any hit is a leak.
          if (scope.numbers.has(term) && ok(answer.status) && typeof total === "number" && total > 0) leaks.push(`${op.key} [search] ${url}: ${total} hit(s) for an out-of-scope number`);
        }
      }
      const filter = op.query.find((p) => NODE_FILTERS[p.name] && scope.node[NODE_FILTERS[p.name]!]);
      if (filter && !op.path.includes("{")) {
        const base = requiredQuery(world, op);
        const url = `${op.path}?${new URLSearchParams(base)}`;
        const [mine, theirs] = [await asP("GET", url), await asA(`${op.path}?${new URLSearchParams({ ...base, [filter.name]: scope.node[NODE_FILTERS[filter.name]!]! })}`)];
        const differ = ok(mine.status) && ok(theirs.status) ? countMismatches(counts(mine.json), counts(theirs.json)) : [];
        const verdict: Verdict = differ.length ? { verdict: "leak", why: `totals differ from A filtered by ${filter.name}: ${differ.slice(0, 6).join("; ")}` }
          : ok(mine.status) && ok(theirs.status) ? { verdict: "pass", why: `equal to A filtered by ${filter.name}` } : { verdict: "inconclusive", why: `B ${mine.status}, A filtered ${theirs.status}` };
        record({ op: op.key, direction: "count", url, status: mine.status, target: "kind", ...verdict }, mine);
      }
    }

    // 2. The surfaces the audit names: each must be exercised (answered and scanned in scope, or refused where A is answered).
    const unexercised: string[] = [];
    for (const surface of scope.surfaces) {
      if (!surface.url) {
        unexercised.push(`${surface.name}: ${surface.missing}`);
        continue;
      }
      if (surface.out) await readOut(`surface: ${surface.name}`, surface.url, "kind", surface.record ?? false, "surface");
      else await readIn(`surface: ${surface.name}`, surface.url, "kind", "surface");
      const verdict = rows.at(-1)!;
      if (verdict.verdict === "inconclusive") unexercised.push(`${surface.name}: ${verdict.why} (${surface.url})`);
    }

    // 3. Writes aimed at out-of-scope targets: refused, and nothing written (A's reads of those targets are unchanged).
    const before = await Promise.all(scope.snapshot.map(async (url) => stable((await asA(url)).json)));
    for (const op of OPS.filter((o) => !o.read && !o.multipart)) {
      for (const direction of ["out-sibling", "out-other"] as const) {
        const built = await urlFor(op, direction, false);
        let named = false;
        const body = op.body ? sample(doc, op.body, (kind) => {
          const value = scope.pick(kind, direction);
          if (value) named = true;
          return value;
        }) : undefined;
        if (!built || (built.target === "none" && !named)) continue;
        const answer = await asP(op.method, built.url, body);
        const leaked = outOf(answer).filter((label) => !label.startsWith("id:"));
        // A preview or preflight only reads, and a self-service write may ignore a field it does not use: both are
        // judged by what they answer.
        const reads = READ_LIKE.test(op.path) || /^\/api\/v[12]\/me\//.test(op.path);
        // A bulk command answers 200 with a result per row: it is judged by those rows, not by its status.
        const bulk = ok(answer.status) ? bulkRows(answer.json) : null;
        const verdict: Verdict = bulk === "refused" && !leaked.length ? { verdict: "pass", why: "every row refused" }
          : ok(answer.status) && !reads ? { verdict: "leak", why: bulk === "accepted" ? "a bulk row aimed at an out-of-scope target went through" : "a write aimed at an out-of-scope target was accepted" }
          : ok(answer.status) && outOf(answer).length ? { verdict: "leak", why: `answered with ${outOf(answer).slice(0, 6).join(", ")}` }
          : ok(answer.status) ? { verdict: "inconclusive", why: "a read-like or self-service call answered without out-of-scope data" }
          : leaked.length ? { verdict: "leak", why: `the refusal names ${leaked.slice(0, 6).join(", ")}` }
          : answer.status === 403 || (answer.status === 404 && codeOf(answer.text)) ? { verdict: "pass", why: `refused ${answer.status}` }
          : { verdict: "inconclusive", why: `answered ${answer.status} before scope was judged` };
        record({ op: op.key, direction, url: built.url, status: answer.status, target: built.target === "none" ? "kind" : built.target, ...verdict }, answer);
      }
    }
    const after = await Promise.all(scope.snapshot.map(async (url) => stable((await asA(url)).json)));
    scope.snapshot.forEach((url, i) => {
      if (JSON.stringify(before[i]) !== JSON.stringify(after[i])) leaks.push(`the write sweep changed ${url} (read as A): an out-of-scope write was applied`);
    });

    // 4. The ledger: every call, and coverage as operations with at least one conclusive call over operations in the areas.
    const conclusive = new Set(rows.filter((r) => r.verdict !== "inconclusive" && !r.op.startsWith("surface: ")).map((r) => r.op));
    const summary = {
      persona: who, world_seed: world.seeded, operations_relevant: OPS.length, operations_conclusive: conclusive.size,
      not_called: OPS.filter((o) => !rows.some((r) => r.op === o.key)).map((o) => `${o.key}${o.stream ? " (stream)" : o.multipart ? " (multipart)" : ""}`),
      inconclusive: OPS.filter((o) => rows.some((r) => r.op === o.key) && !conclusive.has(o.key)).map((o) => o.key),
      // Still a server fault or no answer after the retries: no verdict either way, never read as "no leak".
      no_verdict: rows.filter((r) => r.status >= 500 || r.status === 0 || (r.a_status !== undefined && (r.a_status >= 500 || r.a_status === 0)))
        .map((r) => `${r.op} [${r.direction}] ${r.url} → B ${r.status}${r.a_status !== undefined ? `, A ${r.a_status}` : ""} after ${r.retries ?? 0} retries`),
      retries: { total: rows.reduce((n, r) => n + (r.retries ?? 0), 0), calls_retried: rows.filter((r) => (r.retries ?? 0) > 0).length },
      in_scope_refused: rows.filter((r) => r.direction === "in" && r.status === 403).map((r) => `${r.op} ${r.code ?? ""}`),
      accepted: rows.filter((r) => r.why.startsWith("accepted (")).map((r) => `${r.op}: ${r.why}`),
      unexercised_surfaces: unexercised, aggregate_suspects: suspects, leaks,
    };
    await info.attach(`blindness-${who}`, { contentType: "application/json", body: JSON.stringify({ summary, rows }, null, 2) });
    info.annotations.push({ type: "coverage", description: `${who}: ${conclusive.size} / ${OPS.length} relevant operations judged conclusively` });
    info.annotations.push({ type: "no-verdict", description: `${who}: ${summary.no_verdict.length} calls ended in a server fault or no answer after retries` });
    for (const s of suspects) info.annotations.push({ type: "aggregate-suspect", description: s });
    expect.soft(unexercised, `persona ${who}: surfaces the audit names that this run could not judge`).toEqual([]);
    expect(leaks, `persona ${who} saw or changed out-of-scope data (release blocker)`).toEqual([]);
  });
}

/** Who and what is in and out of a persona's scope, as tokens for the leak scan and targets for each direction. */
function scopeOf(world: World, who: "B" | "Bdept") {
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
  type Surface = { name: string; url?: string; out?: boolean; record?: boolean; missing?: string };
  const needs = (name: string, id: string | undefined, url: (id: string) => string, rest: Omit<Surface, "name" | "url" | "missing"> = {}): Surface =>
    id ? { name, url: url(id), ...rest } : { name, missing: `the world has none (seed: ${world.seeded.join("; ") || "not run"})` };
  const surfaces: Surface[] = [
    { name: "roster list and total", url: "/api/v1/employees?limit=1000" },
    { name: "roster facets", url: "/api/v1/employees/facets" },
    { name: "roster search for an out-of-scope name", url: `/api/v1/employees?${new URLSearchParams({ search: target["out-sibling"].name })}` },
    { name: "directory search for an out-of-scope number", url: `/api/v1/directory/people?${new URLSearchParams({ search: target["out-other"].number })}` },
    { name: "to-do band", url: "/api/v1/me/action-inbox" },
    { name: "roster export", url: "/api/v1/employees/export.csv?export_purpose=INTERNAL_REVIEW&layout=register" },
    { name: "worker register export, own workplace", url: register(workplace.id) },
    { name: "worker register export, another workplace", url: register(outPlace.id), out: true },
    { name: "out-of-scope person by id", url: `/api/v1/employees/${target["out-sibling"].id}`, out: true, record: true },
    { name: "out-of-scope person in another entity by id", url: `/api/v1/employees/${target["out-other"].id}`, out: true, record: true },
    { name: "org chart", url: "/api/v1/org-structure" },
    { name: "access log", url: `/api/v1/access/access-log?period=${world.month}` },
    { name: "notifications", url: "/api/v1/me/notifications" },
    ...["pending", "upcoming", "requested", "reference", "completed"].map((box) => ({ name: `approvals: ${box}`, url: `/api/v1/approvals?box=${box}` })),
    needs("approval document in scope", inApproval?.id, (id) => `/api/v1/approvals/org_change:${id}`),
    needs("approval document of another entity", outApproval?.id, (id) => `/api/v1/approvals/org_change:${id}`, { out: true, record: true }),
    needs("payroll run of the scope's legal entity", inRun?.id, (id) => `/api/v1/payroll/runs/${id}?limit=1000`),
    needs("payroll run of another legal entity", outRun?.id, (id) => `/api/v1/payroll/runs/${id}`, { out: true, record: true }),
    needs("roster import run holding the scope and others", mixedImport?.id, (id) => `/api/v1/employee-import-runs/${id}`),
    needs("roster import run of another workplace only", outImport?.id, (id) => `/api/v1/employee-import-runs/${id}`, { out: true, record: true }),
    { name: "attendance month", url: `/api/v1/attendance/month?month=${world.attendanceMonth}` },
    { name: "out-of-scope person's attendance month", url: `/api/v1/attendance/people/${target["out-sibling"].id}/month?month=${world.attendanceMonth}`, out: true, record: true },
  ];
  return {
    inPeople, outTokens, inTokens, pick, surfaces,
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

/** Required query parameters of a read, filled for the audited month. */
function requiredQuery(world: World, op: Operation) {
  return Object.fromEntries(op.query.filter((p) => p.required).map((p) => [p.name, readValue(world, p, op.path)]));
}

/**
 * A read's parameter value where the contract asks for a month or a date: attendance reads take the seeded attendance
 * month, everything else the payroll month, and a date is the 15th of it.
 */
function readValue(world: World, param: Operation["query"][number], path: string) {
  const schema = deref(doc, param.schema) ?? {};
  const month = path.includes("/attendance") ? world.attendanceMonth : world.month;
  if (/\\d\{4\}-\\d\{2\}\$/.test(schema.pattern ?? "") || /month|period/i.test(param.name)) return month;
  if (schema.format === "date" || /date|_on$|^from$|^to$/.test(param.name)) return `${month}-15`;
  return paramValue(doc, param);
}

const codeOf = (text: string) => {
  try { return (JSON.parse(text) as { error?: { code?: string } }).error?.code ?? null; } catch { return null; }
};

type Session = { bearer: () => string; refresh: () => Promise<string> };
type Answer = { status: number; text: string; json: unknown; note?: string; retries: number };

/**
 * One call under a session's bearer. A 401 takes a fresh token once. A 503 (the server shedding load), a 429 or no
 * answer at all is sent again with backoff, up to five times, and the count is kept: a call that still ends that way
 * has no verdict.
 */
function sender(request: APIRequestContext) {
  return async function send(session: Session, method: string, url: string, data?: unknown): Promise<Answer> {
    let retries = 0, refreshed = false;
    const later = () => new Promise((r) => setTimeout(r, Math.min(15_000, 1_000 * 2 ** ++retries)));
    for (;;) {
      let response: APIResponse;
      try {
        response = await request.fetch(url, {
          method, data: method === "GET" ? undefined : data ?? {}, failOnStatusCode: false, maxRedirects: 0, maxRetries: 0, timeout: 30_000,
          headers: { authorization: session.bearer(), ...(method === "GET" ? {} : { "Idempotency-Key": randomUUID() }) },
        });
      } catch {
        if (retries < 5) { await later(); continue; }
        // A request error can carry the Authorization header: only its class is kept.
        return { status: 0, text: "", json: null, note: "request failed", retries };
      }
      try {
        if (response.status() === 401 && !refreshed) { refreshed = true; await session.refresh(); continue; }
        if ([429, 503].includes(response.status()) && retries < 5) { await later(); continue; }
        const type = response.headers()["content-type"] ?? "";
        const body = await response.body();
        const text = type.includes("spreadsheetml") ? await workbookText(body) : /json|text|csv/.test(type) || !type ? body.toString("utf8") : "";
        const note = text || !body.length ? undefined : `binary ${type} not scanned`;
        let json: unknown = null;
        if (type.includes("json")) try { json = JSON.parse(text); } catch { json = null; }
        return { status: response.status(), text, json, note, retries };
      } finally {
        await response.dispose();
      }
    }
  };
}

/** Every cell of an xlsx download as text, so an export is scanned like any other answer. */
async function workbookText(body: Buffer) {
  const book = new ExcelJS.Workbook();
  try { await book.xlsx.load(body as unknown as ArrayBuffer); } catch { return ""; }
  const lines: string[] = [];
  book.eachSheet((sheet) => sheet.eachRow((row) => lines.push((row.values as unknown[]).map((v) => (v == null ? "" : typeof v === "object" ? JSON.stringify(v) : String(v))).join("\t"))));
  return lines.join("\n");
}
