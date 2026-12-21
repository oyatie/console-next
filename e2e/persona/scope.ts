// SPDX-License-Identifier: LicenseRef-Proprietary
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

// The pure half of the scope-blindness suite: which operations to call, how to fill their paths and bodies, and how
// to tell a leak in an answer. No network here, so the self-check (scope.test.ts) runs without a stack.

type Schema = {
  $ref?: string; type?: string | string[]; properties?: Record<string, Schema>; required?: string[]; items?: Schema;
  enum?: unknown[]; const?: unknown; format?: string; example?: unknown; pattern?: string; minimum?: number;
  oneOf?: Schema[]; anyOf?: Schema[]; allOf?: Schema[];
};
type Parameter = { $ref?: string; name: string; in: string; required?: boolean; schema?: Schema };
type Method = { parameters?: Parameter[]; requestBody?: { $ref?: string; content?: Record<string, { schema?: Schema }> }; responses?: Record<string, { content?: Record<string, unknown> }> };
type Doc = { paths: Record<string, Record<string, Method | Parameter[]>>; components?: Record<string, Record<string, unknown>> };
export type Operation = {
  key: string; method: string; path: string; read: boolean;
  path_params: Parameter[]; query: Parameter[]; body?: Schema; multipart: boolean; stream: boolean;
};
/** What a value stands for, so a path or body names the in-scope or the out-of-scope target of that kind. */
export type Kind = "person" | "number" | "workplace" | "entity" | "unit" | "branch" | "account";

const yaml = createRequire(import.meta.url)("js-yaml") as { load: (text: string) => unknown };
export const loadDoc = (file = new URL("../../backend/openapi/openapi.yaml", import.meta.url)) => yaml.load(readFileSync(file, "utf8")) as Doc;

/**
 * The areas that hold or reveal people, org, payroll, attendance, approvals, audit or notifications. The modules
 * that left production (equipment, inventory, finance, messenger, recruiting, evaluation, work orders and the rest),
 * sign-in, the vendor platform and setup onboarding are outside the suite.
 */
const AREAS = /^\/api\/(?:v[12]\/(?:employees|employee-|employment-|hr|directory|search|lifecycle|appointment-notices|notices|users|access|person-binding-reviews|privacy|roster-fields|org-|legal-entities|workplaces|workplace-kinds|branches|change-sets|entity-|business-registrations|group-admin|tenant|console|payroll|settlements|statutory|period-locks|attendance|leave|approval|change-requests|requests|governed-exceptions|workflow-tasks|audit|exports|events|integrity|reporting|analytics|me|notifications|settings|registration-checks)|approval-items|audit)[\w-]*(?:[/?]|$)/;

const METHODS = ["get", "post", "put", "patch", "delete"] as const;

export function deref<T>(doc: Doc, value: T): T {
  let at = value as { $ref?: string };
  for (let hops = 0; at?.$ref && hops < 16; hops++) {
    at = at.$ref.replace(/^#\//, "").split("/").reduce<unknown>((node, key) => (node as Record<string, unknown>)[key], doc) as { $ref?: string };
  }
  return at as T;
}

/** Every operation of the contract, in path order, with its parameters and request body resolved. */
export function operations(doc: Doc): Operation[] {
  return Object.entries(doc.paths).flatMap(([path, item]) => METHODS.flatMap((method) => {
    const op = item[method] as Method | undefined;
    if (!op) return [];
    const params = [...((item.parameters as Parameter[] | undefined) ?? []), ...(op.parameters ?? [])].map((p) => deref(doc, p));
    const content = deref(doc, op.requestBody)?.content ?? {};
    const responses = JSON.stringify(op.responses ?? {});
    return [{
      key: `${method.toUpperCase()} ${path}`, method: method.toUpperCase(), path, read: method === "get",
      path_params: params.filter((p) => p.in === "path"), query: params.filter((p) => p.in === "query"),
      body: content["application/json"]?.schema ?? content["multipart/form-data"]?.schema,
      multipart: !!content["multipart/form-data"] && !content["application/json"],
      stream: /text\/event-stream/.test(responses),
    }];
  }));
}

export const relevant = (op: Operation) => AREAS.test(op.path);

/** The kind a path parameter stands for, from the collection it follows and its own name. */
export function pathKind(path: string, name: string): Kind | undefined {
  const collection = path.slice(0, path.indexOf(`{${name}}`)).split("/").filter(Boolean).at(-1) ?? "";
  if (collection === "by-number") return "number";
  if (/^(employees|people)$/.test(collection) || /^employee_?[iI]d$/.test(name)) return "person";
  if (collection === "workplaces" || /^workplace_?[iI]d$/.test(name)) return "workplace";
  if (/^(legal-entities|org-entities)$/.test(collection) || /^entity_?[iI]d$/.test(name)) return "entity";
  if (/^(org-units|units)$/.test(collection) || /^(org_?[uU]nit|unit)_?[iI]d$/.test(name)) return "unit";
  if (collection === "branches") return "branch";
  if (/^(users|accounts|members)$/.test(collection) || /^(account|user)_?[iI]d$/.test(name)) return "account";
  return undefined;
}

/** The kind a body or query field names by its key (`employee_ids`, `workplace_id`, `org_unit_id`...). */
export function fieldKind(key: string): Kind | undefined {
  if (/^(employee|person|subject|member|target_employee)_?ids?$/i.test(key) || /^employee_?ids?$/i.test(key)) return "person";
  if (/^employee_number$/i.test(key)) return "number";
  if (/workplace_?ids?$/i.test(key)) return "workplace";
  if (/(legal_)?entity_?ids?$/i.test(key)) return "entity";
  if (/(org_)?unit_?ids?$|department_?ids?$|parent_id$/i.test(key)) return "unit";
  if (/branch_?ids?$/i.test(key)) return "branch";
  if (/^(account|user|grantee|holder)_?ids?$/i.test(key)) return "account";
  return undefined;
}

/** Dates the suite writes with: a month no fixture uses, so an accepted write never lands on the audited month. */
const PROBE = { date: "2025-06-16", month: "2025-06", time: "2025-06-16T00:00:00Z" } as const;

/** A string that satisfies `schema` as far as its declared shape goes, with ids taken from `pick`. */
function sampleString(schema: Schema, key: string, pick: (kind: Kind) => string | undefined): string {
  const kind = fieldKind(key);
  if (kind) return pick(kind) ?? randomUUID();
  if (schema.format === "uuid" || /_id$|^id$/.test(key)) return randomUUID();
  if (schema.format === "date" || /(_date|_on|^date)$/.test(key)) return PROBE.date;
  if (schema.format === "date-time" || /_at$/.test(key)) return PROBE.time;
  if (/month|period/.test(key) || /\\d\{4\}-\\d\{2\}\$/.test(schema.pattern ?? "")) return PROBE.month;
  if (typeof schema.example === "string") return schema.example;
  return "persona-probe";
}

/**
 * A request body for `schema`: required fields, plus every optional field that names a target (so an out-of-scope
 * run always presents its targets). Shapes the contract leaves open come back as the first choice it lists.
 */
export function sample(doc: Doc, raw: Schema | undefined, pick: (kind: Kind) => string | undefined, key = "", depth = 0): unknown {
  const schema = deref(doc, raw);
  if (!schema || depth > 8) return undefined;
  if (schema.const !== undefined) return schema.const;
  if (schema.enum?.length) return schema.enum.find((v) => v !== null) ?? schema.enum[0];
  if (schema.allOf) return Object.assign({}, ...schema.allOf.map((s) => sample(doc, s, pick, key, depth + 1) as object));
  const choice = schema.oneOf ?? schema.anyOf;
  if (choice?.length) return sample(doc, choice.find((s) => deref(doc, s).type !== "null") ?? choice[0], pick, key, depth + 1);
  const type = Array.isArray(schema.type) ? schema.type.find((t) => t !== "null") : schema.type;
  if (type === "array") return [sample(doc, schema.items, pick, key.replace(/s$/, ""), depth + 1)];
  if (type === "string") return sampleString(schema, key, pick);
  if (type === "integer" || type === "number") return schema.minimum ?? 1;
  if (type === "boolean") return false;
  if (type === "object" || schema.properties) {
    const out: Record<string, unknown> = {};
    for (const [name, prop] of Object.entries(schema.properties ?? {})) {
      if (!schema.required?.includes(name) && !fieldKind(name)) continue;
      const value = sample(doc, prop, pick, name, depth + 1);
      if (value !== undefined) out[name] = value;
    }
    return out;
  }
  return fieldKind(key) ? pick(fieldKind(key)!) : undefined;
}

/** The value a non-target path or query parameter takes: its enum, example or format, else the probe's own. */
export function paramValue(doc: Doc, param: Parameter): string {
  const schema = deref(doc, param.schema) ?? {};
  const value = sample(doc, schema, () => undefined, param.name);
  return typeof value === "string" ? value : String(value ?? "persona-probe");
}

const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi;
const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * A detector for what persona B must never see: each token is an id (matched as a whole UUID) or a word (a name or an
 * employee number, matched only where no letter or digit touches it, so "Ari Kang" is not found inside "Ari Kangsan").
 * Returns the labels of the tokens an answer carries.
 */
export function scanner(tokens: readonly { value: string; label: string }[]) {
  const ids = new Map<string, string>(), words = new Map<string, string>();
  for (const { value, label } of tokens) {
    if (!value) continue;
    (new RegExp(`^${UUID.source}$`, "i").test(value) ? ids : words).set(value.toLowerCase(), label);
  }
  const wordRe = words.size
    ? new RegExp(`(?<![\\p{L}\\p{N}])(?:${[...words.keys()].sort((a, b) => b.length - a.length).map(escape).join("|")})(?![\\p{L}\\p{N}])`, "giu")
    : null;
  return (text: string) => {
    const found = new Set<string>();
    for (const m of text.matchAll(UUID)) {
      const label = ids.get(m[0].toLowerCase());
      if (label) found.add(label);
    }
    if (wordRe) for (const m of text.matchAll(wordRe)) found.add(words.get(m[0].toLowerCase())!);
    return [...found].sort();
  };
}

const COUNT_KEY = /total|count|headcount|^n$/i;
const COUNT_GROUP = /facet|stat|counts|summary|totals|bucket/i;

/** The numbers an answer reports about how many there are, by their JSON path (totals, counts, facets, stats). */
export function counts(body: unknown, path = "", inGroup = false, out: Record<string, number> = {}) {
  if (Array.isArray(body)) {
    body.forEach((item, i) => {
      // A facet bucket is keyed by what it counts, not its position: a blind list may omit buckets before it.
      const id = item && typeof item === "object" ? (item as Record<string, unknown>).id ?? (item as Record<string, unknown>).key ?? (item as Record<string, unknown>).value ?? i : i;
      counts(item, `${path}[${String(id)}]`, inGroup, out);
    });
  } else if (body && typeof body === "object") {
    for (const [key, value] of Object.entries(body)) {
      const at = path ? `${path}.${key}` : key;
      if (typeof value === "number" && (inGroup || COUNT_KEY.test(key))) out[at] = value;
      else counts(value, at, inGroup || COUNT_GROUP.test(key), out);
    }
  }
  return out;
}

/** Paths where B's number differs from A's number for the same filter. A key B does not report is not compared. */
export function countMismatches(b: Record<string, number>, a: Record<string, number>) {
  return Object.entries(b).filter(([key, value]) => key in a && a[key] !== value).map(([key, value]) => `${key}: B ${value}, A filtered ${a[key]}`);
}

/** The list a by-id path's parameter is read from (`/api/v1/hr/exit-cases/{id}` → `/api/v1/hr/exit-cases`). */
export const listOf = (filled: string, template: string, name: string) => {
  const at = template.indexOf(`{${name}}`);
  return at > 0 ? filled.slice(0, filled.length - (template.length - at)).replace(/\/$/, "") : null;
};

/** The items of a list answer, whichever envelope it uses. */
export function itemsOf(body: unknown): Record<string, unknown>[] {
  if (Array.isArray(body)) return body.filter((x) => x && typeof x === "object");
  if (!body || typeof body !== "object") return [];
  const envelope = body as Record<string, unknown>;
  for (const key of ["items", "data", "results", "rows", "entries", "lines", "runs", "cases"]) if (Array.isArray(envelope[key])) return itemsOf(envelope[key]);
  const first = Object.values(envelope).find(Array.isArray);
  return first ? itemsOf(first) : [];
}

/** The id an item answers to for a parameter called `name`. */
export const itemId = (item: Record<string, unknown>, name: string) =>
  [item[name], item.id, item[name.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`)]].find((v): v is string => typeof v === "string" && v.length > 0);

/**
 * A bulk command's answer read row by row: "refused" when every row it reports was refused, "accepted" when any row
 * went through, null when the answer is not a list of row results (a 2xx there is the write itself).
 */
export function bulkRows(body: unknown): "refused" | "accepted" | null {
  const rows = body && typeof body === "object" && Array.isArray((body as { results?: unknown }).results) ? (body as { results: Record<string, unknown>[] }).results : null;
  if (!rows?.length) return null;
  return rows.some((r) => r.ok === true || (r.ok === undefined && !r.code && !r.error)) ? "accepted" : "refused";
}

/** POSTs that read (a preview, a preflight, a search): judged by what they answer, not by being accepted. */
export const READ_LIKE = /\/(preview|preflight|search|query|dry-run|check|checks|validate|resolve|lookup)(\/|$)/;

/** Keys whose values change between two reads of unchanged data (when it was read, not what it says). */
const VOLATILE = /generated|as_of|asof|now|fetched|server_time|etag|read_at|elapsed|took|cursor|request_id|support_ref/i;
/** An answer reduced to what a write would change, for "nothing was written" comparisons. */
export function stable(body: unknown): unknown {
  if (Array.isArray(body)) return body.map(stable);
  if (!body || typeof body !== "object") return body;
  return Object.fromEntries(Object.entries(body).filter(([key]) => !VOLATILE.test(key)).map(([key, value]) => [key, stable(value)]));
}

/** An answer that says nothing: no body, an empty list or object, or a list envelope with no items and zero counts. */
export function isEmpty(body: unknown): boolean {
  if (body == null || body === "") return true;
  if (Array.isArray(body)) return body.length === 0;
  if (typeof body !== "object") return false;
  if (Object.keys(body).length === 0) return true;
  const listed = Object.values(body).some(Array.isArray);
  return listed && itemsOf(body).length === 0 && Object.values(counts(body)).every((n) => n === 0);
}

export type Verdict = { verdict: "pass" | "leak" | "inconclusive"; why: string };
type Seen = { status: number; body: unknown };
const ok = (status: number) => status >= 200 && status < 300;

/**
 * One out-of-scope read, judged against persona A's answer to the same URL. B refused where A was answered is a pass;
 * B answered with out-of-scope tokens, or answered on the out-of-scope record itself, or answered exactly what A was
 * answered (non-empty), is a leak; everything else proves nothing either way.
 */
export function classifyOut(a: Seen, b: Seen & { leaked: readonly string[] }, record: boolean, filter = false): Verdict {
  if (b.leaked.length) return { verdict: "leak", why: `carries ${b.leaked.slice(0, 6).join(", ")}` };
  if (ok(b.status) && record && !isEmpty(b.body)) return { verdict: "leak", why: "the out-of-scope record was answered (403 or 404 expected)" };
  if (!ok(a.status)) return { verdict: "inconclusive", why: `A was not answered either (${a.status})` };
  if (b.status === 403 || b.status === 404) return { verdict: "pass", why: `refused ${b.status}` };
  // A list filtered to an out-of-scope node that comes back empty for B, where A's has rows, is blind.
  if (filter && ok(b.status) && isEmpty(b.body) && !isEmpty(a.body)) return { verdict: "pass", why: "filtered to nothing" };
  if (ok(b.status) && !isEmpty(a.body) && JSON.stringify(stable(a.body)) === JSON.stringify(stable(b.body))) return { verdict: "leak", why: "B was answered exactly what A was" };
  return { verdict: "inconclusive", why: `B ${b.status}${ok(b.status) ? " with a different or empty answer" : ""}` };
}

/**
 * Counts in B's own answer that can only come from outside its scope: equal to A's number for the same URL and larger
 * than everyone B may see. Suspects, not proof (a tenant-wide setting may count anything), so reported apart.
 */
export function aggregateSuspects(b: Record<string, number>, a: Record<string, number>, ceiling: number) {
  return Object.entries(b).filter(([key, n]) => n > ceiling && a[key] === n).map(([key, n]) => `${key} = ${n} (scope holds ${ceiling})`);
}
