// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { i18n, loadCatalog, t } from "@console/i18n";
import { StepOwnerControl } from "./step-owner-control";

vi.mock("../../../lib/react/command", () => ({
  useCommand: () => ({ mutate: vi.fn(), isPending: false, error: null }),
}));

beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
});

test("displays persisted step owner name or falls back to required permission", () => {
  const unassigned = renderToStaticMarkup(
    <StepOwnerControl
      stepKey="entity"
      perm="Org edit"
      owner={null}
      accounts={[{ id: "u-1", display_name: "Jisoo Han" }]}
      canAssign={true}
    />,
  );
  expect(unassigned).toContain(t("setup.owner", { owner: "Org edit" }));
  expect(unassigned).toContain(t("setup.owner.change"));

  const assigned = renderToStaticMarkup(
    <StepOwnerControl
      stepKey="entity"
      perm="Org edit"
      owner={{ user_id: "u-1", display_name: "Jisoo Han" }}
      accounts={[{ id: "u-1", display_name: "Jisoo Han" }]}
      canAssign={false}
    />,
  );
  expect(assigned).toContain(t("setup.owner", { owner: "Jisoo Han" }));
  expect(assigned).not.toContain(t("setup.owner.change"));
});
