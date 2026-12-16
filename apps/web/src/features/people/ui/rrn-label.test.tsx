// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog } from "@console/i18n";
import { label, ID_TYPE } from "../../../lib/labels";
import { RrnField } from "./rrn-field";

vi.mock("@tanstack/react-query", async (original) => ({ ...await original<typeof import("@tanstack/react-query")>(), useQuery: () => ({ data: undefined, isPending: false }) }));
vi.mock("./rrn-value", () => ({ RrnValue: ({ masked }: { masked: string }) => <span>{masked}</span> }));
beforeAll(() => loadCatalog("ko"));

const q = { data: { recorded: true, masked: "900101-5******", can_record: false, can_correct: false }, isPending: false, error: null, refetch: async () => undefined } as never;
const field = (idType: string | null) => renderToStaticMarkup(<RrnField employeeId="e" employeeStatus="ACTIVE" idType={idType} who="Sample Person" q={q} editable={false} />);

// A foreign registration number is named as one on the card, not as a resident registration number.
test("the card names the number by its kind", () => {
  expect(field("ARC")).toContain(label(ID_TYPE, "ARC"));
  expect(field("DOMESTIC_RESIDENCE")).toContain(label(ID_TYPE, "DOMESTIC_RESIDENCE"));
  expect(field("RRN")).toContain(label(ID_TYPE, "RRN"));
  expect(field(null)).toContain(label(ID_TYPE, "RRN"));
});
