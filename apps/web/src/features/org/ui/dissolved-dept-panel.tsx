// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Network, RotateCcw } from "lucide-react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { get } from "../../../lib/query";
import { announce } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { STRUCTURE_READS, unitEndQuery } from "../../../reference/org/api";
import { Actions, Facts, PanelShell, Sec } from "../../../reference/org/ui/panel-shell";
import { useUnitEdit } from "../../../reference/org/ui/use-unit-edit";
import css from "../../../reference/org/ui/structure.module.css";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { Dialog } from "../../../ui/dialog";
import { Muted } from "../../../ui/muted/muted";
import { reactivateUnit } from "../api";
import { historyLines } from "../domain/tree";
import { UnitHistory } from "./unit-history";

type Unit = components["schemas"]["OrgUnitHead"];
type Revision = components["schemas"]["OrgUnitRevision"];

/**
 * Side panel for a dissolved department: shows its recorded facts, revision history, and a post-go-live
 * undo-dissolve (reactivate) command when the reader holds org-manage rights.
 */
export function DissolvedDeptPanel({
  unit,
  units,
  setup,
  onClose,
  readOnly = false,
}: {
  unit: Unit;
  units: Unit[];
  setup: boolean;
  onClose: () => void;
  readOnly?: boolean;
}) {
  // Its end options say by its own place whether the reader may open it again; nothing is offered before they do.
  const end = useQuery(unitEndQuery(unit.id)).data;
  const canEdit = useUnitEdit(setup, readOnly || !end?.can_manage);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const detail = useQuery(get("/api/v1/org-units/{id}", { params: { path: { id: unit.id } } }));
  const revisions = detail.data?.revisions ?? [];
  const latest = revisions.reduce<Revision | undefined>(
    (best, rev) => (!best || rev.version > best.version ? rev : best),
    undefined,
  );
  const version = latest?.version;
  const code = latest?.code ?? null;
  const parentName = units.find(u => u.id === unit.parentId)?.name ?? "—";

  const reactivate = useCommand({
    run: (expectedVersion: number, key: string) => reactivateUnit(key, unit.id, expectedVersion),
    invalidates: STRUCTURE_READS,
    settle: true,
    onSuccess: () => {
      setConfirmOpen(false);
      announce(t("orgUnit.reactivate.done", { name: unit.name }));
    },
  });

  return (
    <PanelShell
      crumb={[parentName, unit.name]}
      icon={<Network size={18} aria-hidden />}
      title={unit.name}
      chips={
        <>
          {code && <bdi className={css.code}>{code}</bdi>}
          <Chip tone="neutral">{t("orgUnit.reactivate.dissolvedChip")}</Chip>
        </>
      }
      anchors={[
        { id: "dept-basic", label: t("orgStructure.tab.basic") },
        ...(canEdit ? [{ id: "dept-actions", label: t("orgStructure.tab.actions") }] : []),
        { id: "dept-history", label: t("orgStructure.tab.history", { count: historyLines(revisions).length }) },
      ]}
      onClose={onClose}
    >
      <Sec id="dept-basic" title={t("orgStructure.tab.basic")}>
        <Facts
          rows={[
            { label: t("orgUnit.fact.name"), value: unit.name },
            { label: t("orgUnit.fact.parent"), value: parentName },
            { label: t("orgUnit.fact.code"), value: code ? <bdi className="num">{code}</bdi> : <Muted>{t("orgUnit.code.none")}</Muted> },
          ]}
        />
      </Sec>
      {canEdit && (
        <Sec id="dept-actions" title={t("orgStructure.tab.actions")}>
          <Actions>
            <div>
              <Button
                variant="primary"
                id="act-dept-reactivate"
                className={css.actBtn}
                disabled={reactivate.isPending || version === undefined}
                onClick={() => {
                  reactivate.reset();
                  setConfirmOpen(true);
                }}
              >
                <RotateCcw size={16} aria-hidden />
                {t("orgUnit.act.reactivate")}
              </Button>
            </div>
          </Actions>
        </Sec>
      )}
      <Sec id="dept-history" title={t("entity.history.title")}>
        <QueryState q={detail} layout="list">
          {() => <UnitHistory revisions={revisions} units={units} open />}
        </QueryState>
      </Sec>
      {confirmOpen && version !== undefined && (
        <Dialog
          open
          size="sm"
          title={t("orgUnit.reactivate.title", { name: unit.name })}
          dismissable={!reactivate.isPending}
          onClose={() => setConfirmOpen(false)}
        >
          <div>{t("orgUnit.reactivate.confirm", { name: unit.name })}</div>
          <CommandError error={reactivate.error} />
          <div className="form__actions">
            <Button disabled={reactivate.isPending} onClick={() => setConfirmOpen(false)}>
              {t("common.cancel")}
            </Button>
            <Button
              variant="primary"
              id="act-dept-reactivate-confirm"
              pending={reactivate.isPending}
              onClick={() => reactivate.mutate(version)}
            >
              {t("orgUnit.reactivate.submit")}
            </Button>
          </div>
        </Dialog>
      )}
    </PanelShell>
  );
}
