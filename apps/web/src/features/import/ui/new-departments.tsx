// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { Link } from "@tanstack/react-router";
import { focusSoon, unfocused } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { applySetup, STRUCTURE_READS } from "../../../reference/org/api";
import { entitiesRef } from "../../../reference/entity/api";
import { entityNameText } from "../../../reference/entity/present";
import { ApiError } from "../api";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { Table } from "../../../ui/table";
import { Toolbar } from "../../../ui/toolbar/toolbar";
import type { ImportDryRun } from "../domain/contract";
import { withValue, type Picks } from "../domain/steps";

/**
 * Departments the file names that a row's own workplace does not have, each listed with that workplace and its legal
 * entity (one name may be new at several workplaces). During setup they are created there in one step, and
 * the next check places their people; after go-live the org chart makes them (a change), or the people come in
 * without a department and are placed later. Nothing is created until the person says so.
 */
export function NewDepartments({ dry, picks, busy, onResolve }: { dry: ImportDryRun; picks: Picks; busy: boolean; onResolve: (c: Picks) => void }) {
  const items = dry.review.items.filter((i) => i.reason === "unit_to_create" && i.workplace_id && i.value);
  // Two answer keys (two spellings of one entity or workplace) can name one new department at one workplace: create it once.
  const ops = [...new Map(items.map((i) => [`${i.workplace_id}/${i.value}`, { op: "CREATE" as const, name: i.value!, workplace_id: i.workplace_id! }])).values()];
  const create = useCommand({
    run: (_: undefined, key: string) => applySetup(key, ops),
    invalidates: STRUCTURE_READS,
    announce: () => t("importReview.newUnits.created", { count: ops.length }),
    // The card leaves once the check places its people: focus moves to the check's heading first.
    onSuccess: () => { focusSoon("import-dry"); onResolve(picks); },
  });
  const entities = useQuery({ ...entitiesRef, enabled: items.length > 0 });
  const place = (id: string) => {
    const entity = entities.data?.items.find((e) => e.workplaces.some((w) => w.id === id));
    const workplace = entity?.workplaces.find((w) => w.id === id);
    return entity && workplace ? `${workplace.current?.name ?? ""} · ${entityNameText(entity)}` : "";
  };
  const afterGoLive = create.error instanceof ApiError && create.error.code === "phase_not_setup";
  const org = useRef<HTMLAnchorElement>(null);
  // After go-live the pressed Create gives way to the org chart link, which takes the focus.
  useEffect(() => { if (afterGoLive && unfocused()) org.current?.focus(); }, [afterGoLive]);
  if (items.length === 0) return null;
  const withoutDepartment = () => onResolve(items.reduce((c, i) => withValue(c, "unit_map", i.resolution?.key ?? i.value!, null), picks));
  return (
    <Card titleId="import-new-departments" title={t("importReview.newUnits.title", { count: ops.length })}>
      <Table
        label={t("importReview.newUnits.list")}
        rows={items}
        rowId={(i) => i.id}
        columns={[
          { header: t("importReview.newUnits.col.name"), cell: (i) => i.value },
          { header: t("importReview.newUnits.col.workplace"), cell: (i) => place(i.workplace_id!) },
          { header: t("importReview.newUnits.col.people"), type: "num", cell: (i) => fmtNumber(i.rows) },
        ]}
      />
      <Toolbar>
        {!afterGoLive && (
          <Button variant="primary" disabled={busy || create.isPending} onClick={() => create.mutate(undefined)}>
            {t("importReview.newUnits.create", { count: ops.length })}
          </Button>
        )}
        {afterGoLive && <Link ref={org} to="/org" target="_blank" rel="noopener noreferrer" className={buttonClass("primary")}>{t("importReview.newUnits.openOrg")}</Link>}
        {afterGoLive && <Button disabled={busy} onClick={() => onResolve(picks)}>{t("importReview.checkAgain")}</Button>}
        <Button disabled={busy} onClick={withoutDepartment}>{t("importReview.newUnits.without")}</Button>
      </Toolbar>
      <CommandError error={create.error} />
    </Card>
  );
}
