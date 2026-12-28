// SPDX-License-Identifier: LicenseRef-Proprietary
import { flushSync } from "react-dom";
import type { Root } from "react-dom/client";
import { t } from "@console/i18n";
import { Button } from "../ui/button/button-base";
import { EmptyState } from "../ui/empty-state";

/**
 * Another person has taken over in this browser: nothing of the document stays, so a copy kept for Back holds nothing
 * either. Only a window they did not sign in from says why it is empty.
 */
export function emptyDocument(root: Root, elsewhere: boolean) {
  flushSync(() => root.render(elsewhere && <main className="page"><EmptyState alert title={t("idle.taken")} reason={null}
    actions={<Button variant="primary" onClick={() => location.assign("/")}>{t("idle.taken.open")}</Button>} /></main>));
  for (const el of [...document.body.children]) if (el.id !== "root") el.remove();
  document.title = t("app.name");
}
