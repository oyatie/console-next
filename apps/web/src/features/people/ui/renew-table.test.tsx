// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { RenewTable } from "./renew-table";

beforeAll(() => loadCatalog("ko"));

test("a contract end without an employment type names the type, not the two-year rule", () => {
  const row = (employment_type?: string) => {
    const people = [{ id: "one", name: "Synthetic One", contract_end_date: "2026-10-20", employment_type }] as components["schemas"]["Employee"][];
    return renderToStaticMarkup(<RenewTable people={people} choices={{}} onChoice={() => undefined} refused={new Map()} months={12} tried={false} />);
  };
  const untyped = row();
  expect(untyped).toContain(t("renew.limit.noType"));
  expect(untyped).toContain(t("renew.next.noType"));
  expect(untyped).not.toContain(t("renew.limit.ok"));
  expect(untyped).not.toContain("<select");
  const typed = row("CONTRACT");
  expect(typed).toContain(t("renew.limit.ok"));
  expect(typed).toContain("<select");
});
