// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { ApiError } from "../../../reference/authz/api";
import { i18n, LOCALES, loadCatalog, t } from "@console/i18n";
import { SoleHolderReview } from "./sole-holder-review";

const state = vi.hoisted(() => ({ error: undefined as unknown, settle: undefined as unknown }));
vi.mock("../../../lib/react/command", async (original) => ({
  ...(await original<typeof import("../../../lib/react/command")>()),
  useCommand: (options: { settle?: unknown }) => { state.settle = options.settle; return { mutate: vi.fn(), isPending: false, error: state.error }; },
}));

beforeAll(() => Promise.all(LOCALES.map(loadCatalog)));

const refused = (error: unknown) => {
  state.error = error;
  return renderToStaticMarkup(<SoleHolderReview id="sole_holder_review:00000000-0000-4000-8000-000000000903" />);
};

test.each(LOCALES)("each refusal of a review reads as catalog copy in %s, never as the server's text", (locale) => {
  i18n.set(locale);
  for (const code of [
    "approvals.refuse.sole_holder_review_own", "approvals.refuse.sole_holder_review_unbound", "payroll.refuse.identity_unbound",
    "approvals.refuse.bank_sole_holder_review_own", "approvals.refuse.leave_sole_holder_review_own", "approvals.refuse.identity_unbound",
  ] as const) expect(refused(new ApiError(403, code, "raw"))).toContain(t(code));
  const failed = refused(new ApiError(403, "step_up_failed", "raw"));
  expect(failed).toContain(t("accounts.code.step_up_failed"));
  expect(failed).not.toContain("raw");
});

test("a review stays pending until its own change is read, however long the passkey took", () => {
  refused(undefined);
  expect(state.settle).toBe(true);
});

test("a dismissed passkey prompt is no failure, and a browser without passkeys says so", () => {
  expect(refused(new Error("passkey_cancelled"))).not.toContain('role="alert"');
  expect(refused(new Error("passkey_unavailable"))).toContain(t("auth.passkey.unavailable"));
});
