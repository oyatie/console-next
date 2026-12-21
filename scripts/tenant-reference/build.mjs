// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync, writeFileSync, mkdirSync, copyFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { join } from "node:path";
import { load } from "js-yaml";
import { headings, guides } from "./guides.mjs";

const routes = [
  ["/api/v1/approvals", "listApprovalDocuments", "?box=pending&limit=10"],
  ["/api/v1/me/action-inbox", "listMyActionInbox", "?filter=turn"],
  ["/api/v1/me/notifications/summary", "getNotificationsSummary", ""],
  ["/api/v1/me/notifications/unread-count", "getMyUnreadNotificationCount", ""],
];

// Build a new document from the named operations. Never copy a whole path,
// root metadata, unrelated schemas or the private operations contract.
export function tenantContract(source) {
  const paths = {};
  const components = { securitySchemes: { bearerAuth: source.components.securitySchemes.bearerAuth } };
  function collect(value) {
    if (!value || typeof value !== "object") return;
    if (value.$ref) {
      const match = /^#\/components\/(schemas|responses|parameters|headers)\/([A-Za-z0-9_.-]+)$/.exec(value.$ref);
      if (!match) throw Error("Unexpected reference " + value.$ref);
      const [, group, key] = match;
      if (!Object.hasOwn(source.components[group] ?? {}, key)) throw Error("Missing " + value.$ref);
      components[group] ??= Object.create(null);
      if (!Object.hasOwn(components[group], key)) {
        components[group][key] = source.components[group][key];
        collect(components[group][key]);
      }
    }
    Object.values(value).forEach(collect);
  }
  for (const [path, id] of routes) {
    const item = source.paths[path];
    const op = item?.get;
    if (op?.operationId !== id || JSON.stringify(op.security) !== '[{"bearerAuth":[]}]' ||
        item.parameters || item.servers || op.servers || op.callbacks) throw Error("Review changed operation " + id);
    paths[path] = { get: op };
    collect(op);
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
<main id="${id}"><h1>${title}</h1><p>${lead}</p>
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
  return page(lang, "operator-guide", escape(labels.title), escape(labels.lead),
    `<a lang="${alternate}" href="${ko ? "en" : "index"}.html">${escape(headings[alternate].language)}</a>`,
    guides.map(([key, path, kr, en]) => {
      const [title, action, verify] = ko ? kr : en;
      return [key, title, `<p>${escape(action)}</p><p>${escape(verify)}</p>
        <a href="https://console.cosskorea.com${path}">${escape(labels.open)} ↗</a>`];
    }));
}

function reference(spec) {
  return page("en", "api-reference", "Tenant API", "Preview · " + escape(spec.info.version) +
    " · Use an authorized Console client on your tenant origin. The reference never collects credentials. " +
    "On 401 sign in again. On 403 check the required grant. If a page has a cursor, keep the same filters for the next request.",
    '<a href="openapi.json" download>Download OpenAPI</a>',
    routes.map(([path, id, query]) => {
      const op = spec.paths[path].get;
      const params = (op.parameters ?? []).map(p => escape(p.name) + (p.required ? " (required)" : "")).join(", ");
      return [id, op.summary, `<code>GET ${escape(path + query)}</code>
        <p>${params ? "Query parameters · " + params + "<br>" : ""}Authorization · Bearer token</p>
        <details><summary>Responses</summary><dl>${Object.entries(op.responses).map(([code, res]) =>
          `<dt>${escape(code)}</dt><dd>${escape(res.description ?? res.$ref.split("/").at(-1))}</dd>`).join("")}</dl></details>`];
    }));
}

export function build(out) {
  const spec = tenantContract(load(readFileSync(new URL("../../backend/openapi/openapi.yaml", import.meta.url), "utf8")));
  for (const site of ["api", "docs"]) {
    const dir = join(out, site);
    mkdirSync(dir, { recursive: true });
    for (const name of ["style.css", "search.js", "_headers"]) copyFileSync(new URL(name, import.meta.url), join(dir, name));
    writeFileSync(join(dir, "index.html"), site === "docs" ? guide(true) : reference(spec));
  }
  writeFileSync(join(out, "docs/en.html"), guide(false));
  writeFileSync(join(out, "api/openapi.json"), JSON.stringify(spec, null, 2) + "\n");
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) build(process.argv[2] ?? ".cache/tenant-reference");
