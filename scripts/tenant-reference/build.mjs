// SPDX-License-Identifier: LicenseRef-Proprietary
import { lstatSync, readFileSync, writeFileSync, mkdirSync, readdirSync } from "node:fs";
import { STATUS_CODES } from "node:http";
import { pathToFileURL } from "node:url";
import { join } from "node:path";
import { isDeepStrictEqual } from "node:util";
import { load } from "js-yaml";
import { headings, guides } from "./guides.mjs";

const attendance = { permissions: ["attendance:view", "EmployeeDirectoryRead"], scope: "any", engine: "cedar" };
const payroll = { permission: "pay:view", scope: "any" };

// Examples and instructions describe a read a tenant can perform. Review the permission
// alongside the operation ID so the client guidance cannot silently outlive a grant change.
const routes = [
  ["/api/v1/approvals", "listApprovalDocuments", "?box=pending&limit=10",
    "Review pending approvals", "The pending box lists documents you may review. Apply the same filters when comparing counts."],
  ["/api/v1/me/action-inbox", "listMyActionInbox", "?filter=turn",
    "Find work awaiting you", "Use your own account to list work that currently needs your attention."],
  ["/api/v1/me/notifications/summary", "getNotificationsSummary", "",
    "Group unread notifications by category", "Requires access to notifications. Counts belong to the signed-in recipient."],
  ["/api/v1/me/notifications/unread-count", "getMyUnreadNotificationCount", "",
    "Count your unread notifications", "Requires access to notifications. A refusal leaves the count unknown."],
  ["/api/v1/org-structure", "getOrgStructure", "",
    "Read the organization chart", "Requires organization viewing rights. A department reader sees the current permitted branches and their ancestor names. Leave historical filters unset for this view.",
    { permission: "OrgChangeRead", scope: "any" }],
  ["/api/v1/directory/people", "listDirectoryPeople", "?limit=20&offset=0",
    "Find directory members", "Requires directory viewing rights. A branch filter can narrow your results. Use the same search and increase offset by the number of items returned.",
    { permission: "EmployeeDirectoryRead", scope: "hr" }],
  ["/api/v1/attendance/month", "readAttendanceMonthGrid", "?month=2026-11&limit=100",
    "Read monthly attendance", "Requires attendance or employee viewing rights. Match cells by date. Transfers may hide days outside your scope. Use next_cursor to request the next page until it is absent or null.", attendance],
  ["/api/v1/attendance/days", "readAttendanceDayBoard", "?date=2026-11-19",
    "Review a day of attendance", "Requires attendance or employee viewing rights for the current assignment and the assignment on the selected date. A missing row alone cannot establish an absence.", attendance],
  ["/api/v1/attendance/people/{employee_id}/month", "readAttendancePersonMonth", "?month=2026-11",
    "Review one employee’s full month", "Use employee_id from an authorized month row. A full month requires permission for every assignment. If only part is visible, use the monthly attendance grid.", attendance],
  ["/api/v1/payroll/payslips/me/annual", "reviewMyAnnualWithholding", "?year=2026",
    "Check my yearly withholding", "Requires a linked employee account with self-read access. Only payslips issued to this account are included. Group by legal_entity_id, even when employer names match. If unresolved_count is positive, annual totals are unavailable. Contact payroll. This review does not calculate or file year-end taxes."],
  ["/api/v1/payroll/runs", "listPayrollRuns", "?limit=20&offset=0",
    "List payroll runs", "Requires payroll viewing rights. Department readers see runs containing permitted lines. A sensitive group can require additional access.", payroll],
  ["/api/v1/payroll/runs/{id}", "getPayrollRun", "?limit=50&offset=0",
    "Reconcile payroll register lines", "Use the id from a visible payroll run. A hidden or unknown run returns 404. When scope_limited is true, counts and amounts cover authorized lines across pages. Never add the same totals once per page.", payroll],
];

function validateExample(path, query, op) {
  const params = op.parameters ?? [];
  const values = new URLSearchParams(query);
  const ids = [...path.matchAll(/\{([^}]+)\}/g)].map(match => match[1]);
  if (ids.some(name => !params.some(p => p.name === name && p.in === "path" && p.required)) ||
      [...values.keys()].some(name => !params.some(p => p.name === name && p.in === "query")) ||
      params.some(p => p.in === "path" ? !ids.includes(p.name) :
        p.in !== "query" || (p.required && !values.has(p.name)))) throw Error("Review example for " + op.operationId);
}

// Contract descriptions, titles, examples and extensions are notes between our own engineers. Publish the shape
// only: a keyword not listed here is left out. The reviewed text above is the documentation.
const shape = new Set(["$ref", "type", "format", "enum", "const", "default", "nullable", "properties", "required", "items",
  "prefixItems", "additionalProperties", "allOf", "anyOf", "oneOf", "not", "discriminator", "propertyName", "mapping",
  "minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum", "multipleOf", "minLength", "maxLength", "pattern",
  "minItems", "maxItems", "uniqueItems", "minProperties", "maxProperties", "readOnly", "writeOnly", "deprecated",
  "name", "in", "schema", "style", "explode", "allowReserved", "content", "headers"]);
// The keys under these are names of data, not keywords.
const named = new Set(["properties", "mapping", "content", "headers"]);
function outline(value, names = false) {
  if (Array.isArray(value)) return value.map(item => outline(item));
  if (!value || typeof value !== "object") return value;
  return Object.fromEntries(Object.entries(value).filter(([key]) => names || shape.has(key))
    .map(([key, item]) => [key, outline(item, !names && named.has(key))]));
}
// OpenAPI requires a description on every response: the standard name of its status.
const responsesOf = responses => Object.fromEntries(Object.entries(responses).map(([status, response]) => {
  if (!response.$ref && !STATUS_CODES[status]) throw Error("Review response status " + status);
  return [status, response.$ref ? { $ref: response.$ref } : { description: STATUS_CODES[status], ...outline(response) }];
}));

// Build a new document from the named operations. Never copy a whole path,
// root metadata, unrelated schemas or the private operations contract.
export function tenantContract(source) {
  const paths = {};
  const bearerAuth = { type: "http", scheme: "bearer", bearerFormat: "JWT" };
  if (!isDeepStrictEqual(source.components.securitySchemes.bearerAuth, bearerAuth)) throw Error("Review bearer authentication");
  const components = { securitySchemes: { bearerAuth } };
  function collect(value) {
    if (!value || typeof value !== "object") return;
    if (value.$ref) {
      const match = /^#\/components\/(schemas|responses|parameters|headers)\/([A-Za-z0-9_.-]+)$/.exec(value.$ref);
      if (!match) throw Error("Unexpected reference " + value.$ref);
      const [, group, key] = match;
      if (!Object.hasOwn(source.components[group] ?? {}, key)) throw Error("Missing " + value.$ref);
      components[group] ??= Object.create(null);
      if (!Object.hasOwn(components[group], key)) {
        components[group][key] = { ...(group === "responses" ? { description: key } : {}), ...outline(source.components[group][key]) };
        collect(components[group][key]);
      }
    }
    Object.values(value).forEach(collect);
  }
  for (const [path, id, query, summary, description, grant] of routes) {
    const item = source.paths[path];
    const op = item?.get;
    if (op?.operationId !== id || JSON.stringify(op.security) !== '[{"bearerAuth":[]}]' ||
        !isDeepStrictEqual(op["x-console-authz"], grant) || item.parameters || item.servers ||
        op.servers || op.callbacks || op.requestBody) throw Error("Review changed operation " + id);
    validateExample(path, query, op);
    paths[path] = { get: { operationId: id, summary, description, security: op.security,
      parameters: op.parameters && outline(op.parameters), responses: responsesOf(op.responses) } };
    collect(paths[path]);
  }
  return {
    openapi: source.openapi,
    info: { title: "Console tenant reads · preview", version: source.info.version,
      description: "Read-only selection for authenticated Console clients. Each result is scoped to the signed-in account." },
    servers: [{ url: "https://console.cosskorea.com" }], paths, components,
  };
}

const escape = value => String(value).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
function page(lang, id, title, lead, links, items) {
  const labels = headings[lang];
  return `<!doctype html>
<html lang="${lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="no-referrer"><title>${title} · Console</title>
<link rel="stylesheet" href="style.css"><script src="search.js" defer></script></head>
<body><header><a class="brand" href="https://console.cosskorea.com/">Console</a>
<nav>${links}<a href="https://status.cosskorea.com/">${escape(labels.service)}</a></nav></header>
<main id="${id}"><h1>${title}</h1>${lead ? `<p>${lead}</p>` : ""}
<div class="layout"><aside><label for="search">${escape(labels.search)}</label>
<input id="search" type="search" autocomplete="off">
<p hidden role="status" id="empty">${escape(labels.empty)}</p>
<nav>${items.map(([key, heading]) => `<a href="#${key}">${escape(heading)}</a>`).join("")}</nav></aside>
<div>${items.map(([key, heading, content]) => `<section id="${key}"><h2>${escape(heading)}</h2>${content}</section>`).join("")}</div></div></main></body></html>\n`;
}

function guide(ko) {
  const lang = ko ? "ko" : "en";
  const labels = headings[lang];
  const alternate = ko ? "en" : "ko";
  return page(lang, "operator-guide", escape(labels.title), "",
    `<a lang="${alternate}" href="${ko ? "en" : "index"}.html">${escape(headings[alternate].language)}</a>`,
    guides.map(([key, path, kr, en]) => {
      const [title, introduction, ...body] = ko ? kr : en;
      const steps = body.slice(0, -1).map(step => `<li>${escape(step)}</li>`).join("");
      return [key, title, `<p>${escape(introduction)}</p>${steps && `<ol>${steps}</ol>`}<p>${escape(body.at(-1))}</p>
        <a href="https://console.cosskorea.com${path}">${escape(labels.open)} ↗</a>`];
    }));
}

function reference(spec) {
  return page("en", "api-reference", "Tenant API", "Preview · " + escape(spec.info.version) +
    " · Use an authorized Console client on your tenant origin. The reference never collects credentials. " +
    "Replace each path variable in braces with a value from an authorized response. " +
    "On 401 sign in again. On 403 check the required grant. Keep filters unchanged across pages. " +
    "On 429 respect Retry-After before repeating a read.",
    '<a href="openapi.json" download>Download OpenAPI</a>',
    routes.map(([path, id, query]) => {
      const op = spec.paths[path].get;
      const params = (op.parameters ?? []).map(p => {
        const type = p.schema?.format ?? p.schema?.type;
        return `<dt>${escape(p.name)}</dt><dd>${escape([p.in, type, p.required ? "required" : "optional"].filter(Boolean).join(" · "))}</dd>`;
      }).join("");
      return [id, op.summary, `<code>GET ${escape(path + query)}</code>
        <p>${escape(op.description)}</p>
        ${params ? '<details><summary>Parameters</summary><dl>' + params + '</dl></details>' : ''}
        <details><summary>Responses</summary><dl>${Object.entries(op.responses).map(([code, res]) =>
          `<dt>${escape(code)}</dt><dd>${escape(res.description ?? res.$ref.split("/").at(-1))}</dd>`).join("")}</dl></details>`];
    }));
}

// Regenerate expected content from the reviewed checkout, never from a file
// supplied alongside an artifact. Both roots have the same offline assets.
export function referenceFiles() {
  const spec = tenantContract(load(readFileSync(new URL("../../backend/openapi/openapi.yaml", import.meta.url), "utf8")));
  const asset = name => readFileSync(new URL(name, import.meta.url), "utf8");
  const shared = { "style.css": asset("style.css"), "search.js": asset("search.js"), _headers: asset("_headers") };
  return {
    api: { ...shared, "index.html": reference(spec), "openapi.json": JSON.stringify(spec, null, 2) + "\n" },
    docs: { ...shared, "index.html": guide(true), "en.html": guide(false) },
  };
}

export function build(out) {
  const files = referenceFiles();
  mkdirSync(out, { recursive: true });
  if (!lstatSync(out).isDirectory()) throw Error("Use a dedicated output directory");
  for (const [site, contents] of Object.entries(files)) {
    const dir = join(out, site);
    mkdirSync(dir, { recursive: true });
    // Never follow an old output link, silently drop unrelated files or leave
    // a stale private schema next to an otherwise valid generated reference.
    if (!lstatSync(dir).isDirectory() || readdirSync(dir, { withFileTypes: true }).some(entry =>
      !entry.isFile() || !Object.hasOwn(contents, entry.name) || lstatSync(join(dir, entry.name)).nlink !== 1)) {
      throw Error("Use a clean reference directory for " + site);
    }
  }
  for (const [site, contents] of Object.entries(files)) {
    for (const [name, content] of Object.entries(contents)) writeFileSync(join(out, site, name), content);
  }
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) build(process.argv[2] ?? ".cache/tenant-reference");
