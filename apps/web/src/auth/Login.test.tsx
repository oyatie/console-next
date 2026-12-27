// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { Login } from "./Login";

const search = vi.hoisted(() => ({ code: undefined as boolean | undefined }));
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => vi.fn(), getRouteApi: () => ({ useSearch: () => search }) }));
vi.mock("react", async original => ({ ...await original<typeof import("react")>(), useSyncExternalStore: (_subscribe: unknown, snapshot: () => unknown) => snapshot() }));
vi.mock("@console/api/web", () => ({ passkeysSupported: () => true }));
beforeAll(() => loadCatalog("ko"));

test.each([undefined, true])("code recovery opens the existing code form (code=%s)", code => {
  search.code = code;
  const html = renderToStaticMarkup(<Login />);
  expect(html.includes('<details open="">')).toBe(code === true);
  expect(html.match(/autocomplete="one-time-code"/gi)).toHaveLength(1);
  if (code) {
    expect(html).not.toContain("일회용 코드로 로그인");
    expect(html).toContain("일회용 코드");
    expect(html).toContain('data-code-summary="true"');
    expect(html).toContain(`aria-label="${t("auth.login.code")}"`);
  }
});

test("Login renders SignInPattern in Console experience", () => {
  search.code = undefined;
  const consoleHtml = renderToStaticMarkup(<Login />);
  expect(consoleHtml).toContain('data-pattern="sign-in"');
  expect(consoleHtml).toContain('data-floorplan="sign-in"');
});

test("Login suppresses the 10-character OTP hint when #otp= carries a cop_ operator invite", () => {
  search.code = undefined;
  vi.stubGlobal("window", { location: { hash: "#otp=cop_AbCdEf123456" } });
  try {
    const html = renderToStaticMarkup(<Login />);
    expect(html).toContain('<details open="">');
    expect(html).toContain('value="cop_AbCdEf123456"');
    expect(html).not.toContain("/10");
  } finally {
    vi.unstubAllGlobals();
  }
});
