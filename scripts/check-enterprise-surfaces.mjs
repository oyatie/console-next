// SPDX-License-Identifier: LicenseRef-Proprietary
// Anonymous, read-only checks. Test the release externally, never from the build job.
import { headings } from "./tenant-reference/guides.mjs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const consoleOrigin = "https://console.cosskorea.com";
const known = new Set(["ok", "degraded", "partial", "major", "maint"]);
const recent = (value, now) => {
  const age = now - Date.parse(value);
  return age >= 0 && age <= 300_000;
};

export function statusEvidence(data, now) {
  const samples = data?.evidence?.samples;
  if (!recent(data?.generated_at, now)) return "stale or missing publication";
  if (!Array.isArray(samples) || !samples.some(s => recent(s?.at, now))) return "no recent sample";
}

export function activeEvidence(data, now) {
  if (data?.schema !== 1 || !recent(data.evidence_at, now) ||
      !(Date.parse(data.evidence_expires_at) > now) ||
      // Absent and null both mean no publication deadline of its own; Console reads it the same way.
      (data.publication_expires_at != null && !(Date.parse(data.publication_expires_at) > now))) {
    return "missing or expired evidence";
  }
  const components = data.components ?? {};
  if (!["web", "api", "auth"].every(key => known.has(components[key]?.status))) return "unknown core state";
  // A reported outage proves the feed is working. It still blocks activation.
  if (Object.values(components).some(c => c?.status !== "ok")) return "component not operational";
  if (!Array.isArray(data.incidents) || data.incidents.some(i => i?.stage !== "resolved")) return "unresolved incident";
}

function page(marker) {
  return body => body.includes(marker) ? undefined : "expected page missing";
}
const checks = [
  ["console", "/", "text/html", page('data-experience="console"')],
  ["ops", "/", "text/html", page("Cloudflare Access")],
  ["status", "/", "text/html", page(headings.ko.service)],
  ["status", "/status.json", "application/json", statusEvidence],
  ["status", "/active.json", "application/json", activeEvidence],
  ...["", "/en"].flatMap(prefix => [
    ["status", prefix + "/history.atom", "application/atom+xml", page("<feed")],
    ["status", prefix + "/history.rss", "application/rss+xml", page("<rss")],
  ]),
  ["docs", "/", "text/html", page('id="operator-guide"')],
  ["api", "/", "text/html", page("openapi.json")],
  ["api", "/openapi.json", "application/json", spec =>
    spec?.openapi?.startsWith("3.") && spec.paths?.["/api/v1/approvals"]?.get?.operationId
      ? undefined : "missing tenant contract"],
];

export async function checkSurfaces(request = fetch, now = Date.now(), targets = checks) {
  return Promise.all(targets.map(async ([host, path, type, check]) => {
    const url = "https://" + host + ".cosskorea.com" + path;
    const active = path === "/active.json";
    try {
      const res = await request(url, {
        redirect: host === "ops" ? "follow" : "error",
        signal: AbortSignal.timeout(12_000), credentials: "omit", cache: "no-store",
        headers: active ? { Origin: consoleOrigin } : {},
      });
      const mime = res.headers.get("content-type")?.split(";")[0].trim();
      let issue;
      if (!res.ok) issue = "HTTP " + res.status;
      else if (mime !== type) issue = "expected " + type;
      else if (active && ![consoleOrigin, "*"].includes(res.headers.get("access-control-allow-origin")))
        issue = "Console cannot read this feed";
      else issue = check(type === "application/json" ? await res.json() : await res.text(), now);
      return { url, status: res.status, issue };
    } catch (err) {
      // Avoid logging the URL of a sign-in challenge, its token, or any response body.
      return { url, issue: err.cause?.code ?? err.name };
    }
  }));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [, , mode, root] = process.argv;
  if (mode && (mode !== "--preview" || !root)) throw Error("Expected --preview <artifact directory>");
  // Reuse the exact public page and contract assertions before promotion.
  const results = mode ? await checkSurfaces(async url => {
    const { hostname, pathname } = new URL(url);
    const name = pathname === "/" ? "index.html" : pathname.slice(1);
    const body = await readFile(join(root, hostname.split(".")[0], name));
    return new Response(body, { headers: { "Content-Type": name.endsWith(".json") ? "application/json" : "text/html" } });
  }, Date.now(), checks.filter(([host]) => host === "api" || host === "docs")) : await checkSurfaces();
  console.log(JSON.stringify({ at: new Date().toISOString(), results }, null, 2));
  if (results.some(result => result.issue)) process.exitCode = 1;
}
