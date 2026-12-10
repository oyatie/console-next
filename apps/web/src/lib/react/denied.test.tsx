// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { ApiError, session } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Denied } from "./denied";
import { DeniedRequestForm } from "./denied-request-form";

// Every read the screen asks for, as useQuery receives it: a server render never fetches, so the options are the proof.
const reads: { path?: string; enabled?: unknown }[] = [];
vi.mock("../query", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../query")>();
  return { ...actual, get: (...args: Parameters<typeof actual.get>) => ({ ...actual.get(...args), path: args[0] }) };
});
vi.mock("@tanstack/react-query", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@tanstack/react-query")>();
  return { ...actual, useQuery: (options: Parameters<typeof actual.useQuery>[0]) => (reads.push(options as never), actual.useQuery(options)) };
});
vi.mock("@tanstack/react-router", () => ({
  Link: ({ to, search, children }: { to?: string; search?: Record<string, string>; children: React.ReactNode }) => (
    <a href={`${to ?? "/"}${search ? `?${new URLSearchParams(search)}` : ""}`}>{children}</a>
  ),
}));
beforeAll(() => loadCatalog("ko"));

test.each(["forbidden", "out_of_scope", "scope_tenant_wide_only"])("%s keeps its diagnostic inside the reason disclosure and its support reference visible", code => {
  const error = new ApiError(403, code, "internal basis", [], "operation", true, [], { supportRef: "support-reference" });
  const markup = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><Denied error={error} /></QueryClientProvider>);
  expect(markup).not.toContain("내 권한 보기");
  const visible = markup.replace(/<details>[\s\S]*?<\/details>/g, "");
  expect(visible).not.toContain(`<code translate="no">${code}</code>`);
  const details = markup.match(/<details>[\s\S]*?<\/details>/)?.[0];
  expect(details).toContain(`<code translate="no">${code}</code>`);
  expect(details).toContain(t(code === "out_of_scope" ? "common.denied.scope" : code === "scope_tenant_wide_only" ? "common.denied.tenantWide" : "common.denied.reason"));
  expect(visible).toContain('data-support-reference="support-reference"');
  expect(markup).not.toMatch(/<span[^>]*><\/span>|<p><\/p>/);
  expect(markup).not.toContain("internal basis");
});

test("a local route refusal never invents a server error code", () => {
  const markup = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><Denied /></QueryClientProvider>);
  expect(markup).not.toContain("access_denied");
  expect(markup).not.toContain("<code>");
});

test.each([new ApiError(403, "forbidden", "internal basis"), new TypeError("Failed to fetch")])("a refusal without a server reference leaves no empty wrapper: %s", error => {
  const markup = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><Denied error={error} /></QueryClientProvider>);
  expect(markup).not.toContain('<div class="muted"></div>');
  expect(markup).not.toContain("data-support-reference");
});

test("Denied keeps the request form deferred until opened, and DeniedRequestForm renders reason and submit controls", () => {
  const closed = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><Denied /></QueryClientProvider>);
  expect(closed).toContain(t("common.denied.request"));
  expect(closed).not.toContain("<form");
  expect(closed).not.toContain(t("common.denied.request.reason"));

  const form = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><DeniedRequestForm screen="/people" /></QueryClientProvider>);
  expect(form).toContain("<form");
  expect(form).toContain(t("common.denied.request.reason"));
  expect(form).toContain(t("common.denied.request.send"));
});

test("the way back can carry the page's selection, so a refused record returns to the person it was about", () => {
  const markup = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <Denied error={new ApiError(403, "forbidden", "")} back={{ to: "/people", search: { sel: "person-1" }, label: "person card" }} />
    </QueryClientProvider>,
  );
  expect(markup).toContain('<a href="/people?sel=person-1">person card</a>');
});

test("a platform session's refusal asks no tenant read: no held grants, no granters, no access request", () => {
  const render = () => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><Denied error={new ApiError(403, "forbidden", "")} /></QueryClientProvider>);
  const tenantView = render();
  expect(tenantView).toContain(t("common.denied.mine"));
  expect(tenantView).toContain(t("common.denied.request"));
  const jwt = `h.${btoa(JSON.stringify({ sub: "v1", org: "o1", roles: [], platform: true, read_only: false })).replace(/=+$/, "")}.s`;
  session.set({ access_token: jwt, token_type: "Bearer", refresh_expires_at: "2027-01-01T00:00:00Z", requires_passkey_setup: false });
  try {
    // The tenant routes answer a platform token 401, and a 401 rotates the refresh token under the page.
    reads.length = 0;
    const platformView = render();
    const tenantReads = reads.filter(read => read.path?.startsWith("/api/v1/access/") && read.enabled !== false);
    expect(tenantReads.map(read => read.path), "no tenant read is enabled for a platform session").toEqual([]);
    expect(reads.map(read => read.path), "the screen asked for its granters").toContain("/api/v1/access/granters");
    expect(platformView).not.toContain(t("common.denied.mine"));
    expect(platformView).not.toContain(t("common.denied.request"));
    expect(platformView).not.toContain(t("common.denied.granters.unavailable"));
    expect(platformView).toContain(t("common.denied.why"));
  } finally {
    session.set(null);
  }
});
