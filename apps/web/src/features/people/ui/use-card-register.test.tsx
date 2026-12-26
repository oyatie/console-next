// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { useCardRegister } from "./use-card-register";
import type { Card } from "./use-card";

beforeAll(() => loadCatalog("ko"));

test("the register states a contract end recorded without an employment type", () => {
  function Contract() {
    const { items, value } = useCardRegister({
      e: { hire_date: "2024-03-04" },
      d: { employment: null, pending_employment: { contract_end_date: "2027-03-03" } },
      register: {}, records: {}, facts: {},
    } as unknown as Card);
    return <>{value(items.find((i) => i.key === "contract")!)}</>;
  }
  expect(renderToStaticMarkup(<Contract />)).toContain(fmtDate("2027-03-03"));
});
