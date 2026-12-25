// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { grantRefusal } from "../../../reference/authz/present";
import { Button } from "../../../ui/button/button";
import { commitLabel } from "../../../ui/composer/actions";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { DocRailBody, DocRailSection } from "../../../ui/patterns/document-decision-parts";
import { AccessChoices } from "./access-choices";
import { useAccessMoves } from "./use-access-moves";

/** What becomes of the access on the departments a change closes: chosen here by whoever may, said to everybody else. */
export function AccessMoves({ id, draft, onKept }: { id: string; draft: boolean; onKept?: () => void }) {
  const { q, rows, picked, pick, ready, open, keep, summary } = useAccessMoves(id, { draft, onKept });
  if (!rows.length) return q.error ? <DocRailBody><CommandError error={q.error} /></DocRailBody> : null;
  return (
    <DocRailSection label={t("orgChangeAccess.title")}>
      <PaneHead title={t("orgChangeAccess.title")} meta={summary} level={3} />
      <DocRailBody>
        <AccessChoices rows={rows} choices={picked} onChoose={pick} />
        <CommandError error={keep.error} own={grantRefusal} />
        {open && <Button disabled={!ready} pending={keep.isPending} onClick={() => keep.mutate(undefined)}>{commitLabel({ kind: "orgAccess", mode: "assign" })}</Button>}
      </DocRailBody>
    </DocRailSection>
  );
}
