import { readdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { expect, test } from "vitest";
import { servesPlatform, V1_TIERS } from "./tier-routes";

const AUTH_REST = "backend/crates/platform/auth-rest/src";
const spec = createRequire(import.meta.url)("js-yaml").load(readFileSync("backend/openapi/openapi.yaml", "utf8")) as { paths: Record<string, Record<string, unknown>> };
const served = Object.entries(spec.paths).flatMap(([path, item]) =>
  Object.keys(item).filter(method => ["get", "put", "post", "patch", "delete"].includes(method)).map(method => `${method.toUpperCase()} ${path}`));
const auth = (operation: string) => operation.split(" ")[1]!.startsWith("/api/v1/auth/");

test("the tier table names only served operations and classifies every /api/v1/auth operation in the contract", () => {
  expect(Object.keys(V1_TIERS).filter(operation => !served.includes(operation))).toEqual([]);
  expect(served.filter(auth).filter(operation => !Object.hasOwn(V1_TIERS, operation))).toEqual([]);
});

test("an auth operation is tenant-only exactly when its handler resolves a tenant principal", () => {
  const lib = readFileSync(`${AUTH_REST}/lib.rs`, "utf8");
  const paths = Object.fromEntries([...lib.matchAll(/pub const (\w+): &str = "([^"]+)";/g)].map(([, name, path]) => [name, path]));
  // Each handler's own body; a tenant principal comes from principal_from_headers or resolve_principal* (auth-rest context/request.rs).
  const tenantHandlers = new Set(readdirSync(AUTH_REST, { recursive: true, encoding: "utf8" }).filter(file => file.endsWith(".rs"))
    .flatMap(file => readFileSync(`${AUTH_REST}/${file}`, "utf8").split(/\basync fn /).slice(1))
    .filter(body => /principal_from_headers\(|resolve_principal\w*\(/.test(body.slice(body.indexOf("{"))))
    .map(body => body.slice(0, body.indexOf("("))));
  const routed = [...lib.matchAll(/\.route\(\s*(\w+),\s*([^;]*?)\)\s*(?=\.route|;|$)/g)].flatMap(([, name, methods]) =>
    [...methods!.matchAll(/(get|put|post|patch|delete)\(([\w:]+)\)/g)].map(([, method, handler]) =>
      [`${method!.toUpperCase()} ${paths[name!]}`, tenantHandlers.has(handler!.split("::").pop()!) ? "tenant" : "both"]));
  expect(Object.fromEntries(routed.filter(([operation]) => auth(operation!)))).toEqual(Object.fromEntries(Object.entries(V1_TIERS).filter(([operation]) => auth(operation))));
});

test("the /api/v1 routes the app fetches outside authFetch are named, and each serves a platform session", () => {
  const raw = [["GET", "/api/v1/events"], ["GET", "/api/v1/ws"], ["POST", "/api/v1/client-errors"], ["GET", "/api/v1/release-toggles"], ["GET", "/api/v1/status/events"], ["GET", "/api/v1/status/evidence"]];
  expect(raw.filter(([method, path]) => !servesPlatform(method!, path!))).toEqual([]);
});
