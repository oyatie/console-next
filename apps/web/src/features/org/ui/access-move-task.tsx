// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { grantRefusal } from "../../../reference/authz/present";
import { Button } from "../../../ui/button/button";
import { commitLabel } from "../../../ui/composer/actions";
import { Dialog } from "../../../ui/dialog";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import { AccessChoices } from "./access-choices";
import { useAccessMoves } from "./use-access-moves";

/** Access on a closing department, decided from the inbox by whoever manages access there. */
export function AccessMoveTask({ id }: { id: string }) {
  const [open, setOpen] = useState(false);
  const close = () => setOpen(false);
  const { q, rows, picked, pick, ready, keep } = useAccessMoves(id, { onKept: close, enabled: open });
  const commit = commitLabel({ kind: "orgAccess", mode: "assign" });
  return <>
    <Button size="sm" onClick={() => setOpen(true)}>{commit}</Button>
    <Dialog open={open} title={t("orgChangeAccess.title")} onClose={close}>
      <QueryState q={q} loading={<Skeleton bones={["row"]} label={t("common.loading")} />}>{() => <AccessChoices rows={rows} choices={picked} onChoose={pick} />}</QueryState>
      <CommandError error={keep.error} own={grantRefusal} />
      <div className="form__actions">
        <Button onClick={close}>{t("composer.dismiss")}</Button>
        <Button variant="primary" disabled={!ready} pending={keep.isPending} onClick={() => keep.mutate(undefined)}>{commit}</Button>
      </div>
    </Dialog>
  </>;
}
