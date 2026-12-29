// SPDX-License-Identifier: LicenseRef-Proprietary
// The role editor offers what the server's list of enforced lines says. This compares that list with the server code that
// asks for a permission and with the permissions the API contract declares, in both directions: a line nobody asks for is
// sold and opens nothing, and one that is asked for and not listed cannot be given to anybody.
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { expect, test } from "vitest";
import { featureAccess, operationAccess } from "./gen-feature-access.mjs";

const ROOT = path.resolve(import.meta.dirname, "../backend");
const LEVELS = ["view", "edit", "approve", "export"];
const snake = (name: string) => name.replace(/([a-z])([A-Z])/g, "$1_$2").toLowerCase();

/** Asked for by the server, and not offered on purpose. */
const NOT_OFFERED: Record<string, string> = {
  "todo_request:edit": "the web has no screen to ask a colleague for a task",
  "notice:edit": "the web has no screen to publish a notice",
  "exceptions:approve": "names the decision; org edit or hr_basic edit is what the decider must hold",
};

function rows() {
  const source = readFileSync(path.join(ROOT, "crates/platform/authz/src/access/enforced.rs"), "utf8");
  const kinds = new Map([...source.matchAll(/const (\w+): &\[NodeKind\] = &\[([^\]]*)\]/g)]
    .map(([, name, list]) => [name!, [...list!.matchAll(/NodeKind::(\w+)/g)].map(([, kind]) => snake(kind!).toUpperCase())]));
  return new Map([...source.matchAll(/((?:D::\w+\s*\|?\s*)+)=>\s*\[([^\]]+)\]/g)].flatMap(([, domains, cells]) => {
    const row = cells!.includes(";") ? LEVELS.map(() => "NONE") : cells!.split(",").map((cell) => cell.trim());
    expect(row).toHaveLength(LEVELS.length);
    return [...domains!.matchAll(/D::(\w+)/g)].flatMap(([, domain]) =>
      LEVELS.map((level, i) => {
        expect(kinds.has(row[i]!), row[i]).toBe(true);
        return [`${snake(domain!)}:${level}`, kinds.get(row[i]!)!] as const;
      }));
  }));
}

/** Rust files that ask for a permission: no tests, and not the vocabulary the decisions are written in. */
function rust(dir: string): string[] {
  return readdirSync(path.join(ROOT, dir), { withFileTypes: true }).flatMap((e) => {
    const file = `${dir}/${e.name}`;
    if (e.isDirectory()) return /^(tests|test-support|target)$/.test(e.name) ? [] : rust(file);
    const vocabulary = /platform\/authz\/src\/(?!equipment\.rs|decide\.rs|cedar_pbac\/(visible|support_facts))|policy\/templates|platform\/access\/src\/caveats|me\/authz\.rs|release_gate/;
    return e.name.endsWith(".rs") && !/tests?\.rs$/.test(e.name) && !vocabulary.test(file) ? [file] : [];
  });
}

/** domain:level to one file that asks for it. */
function asked() {
  const features = featureAccess() as Record<string, { domain: string; level: string }>;
  const out = new Map<string, string>();
  const add = (domain: string, level: string, file: string) => out.has(`${domain}:${level}`) || out.set(`${domain}:${level}`, file);
  for (const file of ["crates", "app/src"].flatMap(rust)) {
    const code = readFileSync(path.join(ROOT, file), "utf8")
      .replace(/#\[cfg\(test\)\]\s*mod \w+ \{[\s\S]*?\n\}/g, "").replace(/^\s*\/\/.*$/gm, "");
    for (const [, feature] of code.matchAll(/Feature::(\w+)/g)) if (features[feature!]) add(features[feature!]!.domain, features[feature!]!.level, file);
    for (const [, domain, level] of code.matchAll(/"([a-z_]+)::(view|edit|approve|export)"/g)) add(domain!, level!, file);
    for (const [, domain, level] of code.matchAll(/Domain::(\w+),\s*(Level::\w+|level)\b/g))
      for (const l of level === "level" ? LEVELS : [snake(level!.slice(7))]) add(snake(domain!), l, file);
  }
  return out;
}

type Need = { domain: string; level: string; scopes?: string[] } | { destinations: Need[] } | { allOf: Need[] } | { action: string };
const needs = (n: Need): { domain: string; level: string; scopes?: string[] }[] =>
  "destinations" in n ? n.destinations.flatMap(needs) : "allOf" in n ? n.allOf.flatMap(needs) : "action" in n ? [] : [n];

const table = rows();
const enforced = [...table].filter(([, kinds]) => kinds.length).map(([pair]) => pair);

test("the list is read whole", () => {
  expect(table.size).toBe(46 * LEVELS.length);
  expect(enforced.length).toBeGreaterThan(40);
});

test("every permission the contract declares for a role is on the list, at a scope the operation takes", () => {
  const missing = Object.entries(operationAccess() as Record<string, Need>).flatMap(([operation, need]) => needs(need).flatMap((n) => {
    const pair = `${n.domain}:${n.level}`;
    // No scope kind means the owner account alone.
    if (n.scopes?.length === 0 || NOT_OFFERED[pair]) return [];
    const kinds = table.get(pair) ?? [];
    return kinds.some((kind) => !n.scopes || n.scopes.includes(kind)) ? [] : [`${pair} for ${operation}`];
  }));
  expect(missing).toEqual([]);
});

test("every permission the server asks for can be given, and every line that can be given is asked for", () => {
  const ask = asked();
  // A door written for any level of its domain asks for the levels the domain has; the list says which of them count.
  const named = [...ask].filter(([pair]) => table.has(pair) && (Object.values(featureAccess()) as { domain: string; level: string }[]).some((f) => `${f.domain}:${f.level}` === pair));
  expect(named.filter(([pair]) => !enforced.includes(pair) && !NOT_OFFERED[pair]).map(([pair, file]) => `${pair} in ${file}`)).toEqual([]);
  const declared = new Set(Object.values(operationAccess() as Record<string, Need>).flatMap(needs).map((n) => `${n.domain}:${n.level}`));
  expect(enforced.filter((pair) => !ask.has(pair) && !declared.has(pair))).toEqual([]);
  expect(Object.keys(NOT_OFFERED).filter((pair) => enforced.includes(pair) || !ask.has(pair))).toEqual([]);
});

test("the lines that bring names on the server are the ones the names read is offered for", () => {
  const source = readFileSync(path.join(ROOT, "crates/platform/authz/src/access/enforced.rs"), "utf8");
  const names = source.split("const NAMES")[1]!.split("];")[0]!;
  const brought = [...names.matchAll(/Domain::(\w+), Level::(\w+)/g)].map(([, domain, level]) => `${snake(domain!)}:${snake(level!)}`);
  const read = needs((operationAccess() as Record<string, Need>)["GET /api/v1/employees/names"]!).map((n) => `${n.domain}:${n.level}`);
  expect(brought.sort()).toEqual(read.sort());
  expect(brought.filter((pair) => !enforced.includes(pair))).toEqual([]);
});

test("every refusal of a role, a grant or an invite has its words, never the server's own", () => {
  const crate = "crates/platform/access/src";
  const read = (file: string) => readFileSync(path.join(ROOT, file), "utf8");
  const files = ["actor", "closing", "dto", "grant_ops", "grants", "grants/apply", "grants_store", "invites", "invites_create", "pending", "requests", "roles", "roles_store"];
  const codes = new Set(files.flatMap((f) => [...read(`${crate}/${f}.rs`).matchAll(/(?:AccessError::(?:invalid|conflict|forbidden|not_found)|refused)\(\s*"(\w+)"/g)].map(([, code]) => code!)));
  const lines = read("crates/platform/authz/src/access/catalog.rs").split("impl CatalogError")[1]!.split("\n}")[0]!;
  for (const [, code] of lines.matchAll(/=> "(\w+)"/g)) codes.add(code!);
  expect(codes.size).toBeGreaterThan(35);
  const worded = readFileSync(path.resolve(import.meta.dirname, "../packages/i18n/src/catalogs/ko/access-codes.ts"), "utf8");
  // The request key is the client's own; no person can act on it.
  codes.delete("idempotency_key_invalid");
  expect([...codes].filter((code) => !worded.includes(`"accessCodes.refusal.${code}"`))).toEqual([]);
});
