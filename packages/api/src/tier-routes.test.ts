// SPDX-License-Identifier: LicenseRef-Proprietary
import { readdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { expect, test } from "vitest";
import { FETCHED_DIRECTLY, PLATFORM_V1, servesPlatform, TENANT_AUTH } from "./tier-routes";

const AUTH_REST = "backend/crates/platform/auth-rest/src";
const ONBOARDING_REST = "backend/crates/onboarding/rest/src";
const spec = createRequire(import.meta.url)("js-yaml").load(readFileSync("backend/openapi/openapi.yaml", "utf8")) as { paths: Record<string, Record<string, unknown>> };
const served = Object.entries(spec.paths).flatMap(([path, item]) =>
  Object.keys(item).filter(method => ["get", "put", "post", "patch", "delete"].includes(method)).map(method => `${method.toUpperCase()} ${path}`));
const auth = (operation: string) => operation.split(" ")[1]!.startsWith("/api/v1/auth/");
const crate = (dir: string) => readdirSync(dir, { recursive: true, encoding: "utf8" }).filter(file => file.endsWith(".rs")).map(file => readFileSync(`${dir}/${file}`, "utf8"));

/**
 * The functions in Rust sources that resolve a tenant principal, directly (principal_from_headers or resolve_principal*,
 * auth-rest context/request.rs) or through any chain of the sources' own helpers: the set grows to a fixpoint.
 */
function tenantResolvers(sources: string[]) {
  // Each function's name, and its text from its first brace up to the next function.
  const fns = sources.flatMap(source => source.split(/\bfn (?=\w)/).slice(1)).map(text => ({ name: text.slice(0, text.search(/\W/)), body: text.slice(text.indexOf("{")) }));
  const tenant = new Set(fns.filter(fn => /principal_from_headers\(|resolve_principal\w*\(/.test(fn.body)).map(fn => fn.name));
  // A call by name or path, never a method call: a helper `get` is not `headers.get(...)`.
  const calls = (body: string, name: string) => new RegExp(`(?<![.\\w])${name}(::<[^>]*>)?\\(`).test(body);
  for (let size = 0; size !== tenant.size;) {
    size = tenant.size;
    for (const fn of fns) if (!tenant.has(fn.name) && [...tenant].some(name => calls(fn.body, name))) tenant.add(fn.name);
  }
  return tenant;
}

test("the tier lists, the routes fetched outside authFetch included, name only operations the contract serves", () => {
  expect([...TENANT_AUTH, ...PLATFORM_V1, ...FETCHED_DIRECTLY].filter(operation => !served.includes(operation))).toEqual([]);
});

test("a function that resolves a tenant principal through a chain of helpers counts as resolving one", () => {
  const source = `
    async fn handler(h: HeaderMap) -> Response { respond(load(&h).await) }
    async fn load(h: &HeaderMap) -> Principal { context::<Principal>(h).await }
    async fn context<T>(h: &HeaderMap) -> T { principal_from_headers(h).await }
    async fn published(h: HeaderMap) -> Response { respond(h.load()) }`;
  expect([...tenantResolvers([source])].sort()).toEqual(["context", "handler", "load"]);
});

test("an auth operation refuses a platform token exactly when its handler resolves a tenant principal", () => {
  const lib = readFileSync(`${AUTH_REST}/lib.rs`, "utf8");
  const paths = Object.fromEntries([...lib.matchAll(/pub const (\w+): &str = "([^"]+)";/g)].map(([, name, path]) => [name, path]));
  const tenantHandlers = tenantResolvers(crate(AUTH_REST));
  const routed: Record<string, "tenant" | "both"> = Object.fromEntries([...lib.matchAll(/\.route\(\s*(\w+),\s*([^;]*?)\)\s*(?=\.route|;|$)/g)].flatMap(([, name, methods]) =>
    [...methods!.matchAll(/(get|put|post|patch|delete)\(([\w:]+)\)/g)].map(([, method, handler]) =>
      [`${method!.toUpperCase()} ${paths[name!]}`, tenantHandlers.has(handler!.split("::").pop()!) ? "tenant" : "both"])));
  // Every /api/v1/auth operation in the contract is routed here, so each is classified by its own handler.
  expect(served.filter(auth).filter(operation => !Object.hasOwn(routed, operation))).toEqual([]);
  // The guard is asked as a request would ask it, each path parameter filled, so a templated operation is matched too.
  const guard = (operation: string) => {
    const [method, path] = operation.split(" ") as [string, string];
    return servesPlatform(method, path.replace(/\{[^/]+\}/g, "x")) ? "both" : "tenant";
  };
  const operations = Object.keys(routed).filter(auth);
  expect(Object.fromEntries(operations.map(operation => [operation, guard(operation)]))).toEqual(Object.fromEntries(operations.map(operation => [operation, routed[operation]])));
});

test("the published terms serve a platform token: their read is routed outside the tenant context, to a handler that resolves no tenant principal", () => {
  const lib = readFileSync(`${ONBOARDING_REST}/lib.rs`, "utf8");
  expect(lib).toContain('pub const TERMS_PATH: &str = "/api/v1/onboarding/terms";');
  // with_request_context resolves a tenant principal for every route of the router it wraps; the terms read is merged after it.
  const handler = /with_request_context\(\s*router\b[^)]*\)\s*\.merge\(\s*Router::new\(\)\s*\.route\(\s*TERMS_PATH,\s*get\((\w+)\)\s*\)/.exec(lib)?.[1];
  expect(handler).toBe("terms");
  expect(tenantResolvers(crate(ONBOARDING_REST)).has(handler!)).toBe(false);
  expect(servesPlatform("GET", "/api/v1/onboarding/terms")).toBe(true);
});

test("the general import form serves a platform token: it is routed beside the health probes, to a handler that reads no principal", () => {
  const form = readFileSync("backend/crates/hr/rest/src/import_form.rs", "utf8");
  expect(form).toContain('pub const IMPORT_FORM_GENERAL_PATH: &str = "/api/v1/employees/import/form/general";');
  expect(form).toContain("pub async fn general(headers: HeaderMap)");
  expect(readFileSync("backend/app/src/routes/ops.rs", "utf8")).toMatch(/IMPORT_FORM_GENERAL_PATH,\s*get\(console_hr_rest::import_form::general\)/);
  expect(tenantResolvers([form]).has("general")).toBe(false);
  expect(servesPlatform("GET", "/api/v1/employees/import/form/general")).toBe(true);
});

test("under /api/v1/auth only the tenant-only operations are refused, so one the contract does not know is sent", () => {
  expect(servesPlatform("POST", "/api/v1/auth/an-operation-the-contract-does-not-know")).toBe(true);
  expect(servesPlatform("POST", "/api/v1/auth/admin/otp/issue")).toBe(false);
  expect(servesPlatform("GET", "/api/v1/onboarding/terms")).toBe(true);
  expect(servesPlatform("POST", "/api/v1/onboarding/terms")).toBe(false);
  expect(servesPlatform("GET", "/api/v1/users/me")).toBe(false);
});
