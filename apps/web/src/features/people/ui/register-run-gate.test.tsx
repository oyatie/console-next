// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog } from "@console/i18n";
import { RegisterRunPage } from "./register-run-page";

vi.mock("@tanstack/react-router", () => ({ useNavigate: () => vi.fn() }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({
  isPending: false, isSuccess: true, isError: false, error: null, refetch: vi.fn(),
  data: { is_ops: false, entries: [{ domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind: "LEGAL_ENTITY" } }] },
}) }));
vi.mock("../../../lib/react/denied", () => ({ Denied: () => <section aria-label="Access refused" /> }));
vi.mock("./use-register", () => ({ useRegister: () => ({ mutate: vi.fn() }), useUndoRegister: () => ({ mutate: vi.fn() }), useUndoAll: () => ({ mutate: vi.fn() }) }));
beforeAll(() => loadCatalog("ko"));

// Registering in a row is the sheet's registration repeated: a grant over one legal entity registers into it.
test("an edit grant over one legal entity opens registration in a row", () => {
  expect(renderToStaticMarkup(<RegisterRunPage />)).not.toContain('aria-label="Access refused"');
});
