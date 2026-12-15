// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { GridPreview } from "./grid-preview";

beforeAll(() => loadCatalog("ko"));

const preview = { rows: [], shared_fields: null, step_up_required: false } as unknown as Parameters<typeof GridPreview>[0]["preview"];
const render = (setup: boolean) =>
  renderToStaticMarkup(
    <GridPreview preview={preview} columns={[]} label={(k) => k} show={(_, raw) => raw ?? ""} who={() => undefined}
      reason={null} onReason={() => undefined} memo="" onMemo={() => undefined} tried={false} setup={setup} />,
  );

test("in setup a bulk correction asks no reason", () => {
  expect(render(true)).not.toContain(t("bulkGrid.side.reason"));
});

test("after go-live a bulk correction still asks the reason", () => {
  expect(render(false)).toContain(t("bulkGrid.side.reason"));
});
