// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ROW_SPEC } from "../domain/record-spec";
import { RowEditor } from "./row-editor";

vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, isError: false, error: null, mutate: vi.fn() }) }));
beforeAll(() => loadCatalog("ko"));

const edit = (setup: boolean) =>
  renderToStaticMarkup(
    <RowEditor section="career" spec={ROW_SPEC.career!} reads="/api/v1/employees/{id}/records" initial={{}} setup={setup} onClose={() => undefined} onSave={async () => undefined} />,
  );

test("in setup a record edit asks no why", () => {
  expect(edit(true)).not.toContain(t("empFix.why"));
});

test("after go-live a record edit still asks why", () => {
  expect(edit(false)).toContain(t("empFix.why"));
});
