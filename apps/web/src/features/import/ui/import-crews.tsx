// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { focusSoon } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { Table } from "../../../ui/table";
import { Toolbar } from "../../../ui/toolbar/toolbar";
import { ApiError, assignCrews, crewsQuery } from "../api";
import type { ImportCrews as Crews } from "../domain/contract";
import { heldAsOwn, routeLabel } from "../present";

type Person = Crews["held"][number];

/**
 * The crews the file names, after apply and on their own confirmation: each person joins the crew of that name at
 * the workplace they are placed at, from today. Crews a workplace lacks are made there; someone already in another
 * crew is held and listed. Nothing shows when the file names no crew; an importer who may not assign them is told so.
 */
export function ImportCrews({ runId }: { runId: string }) {
  const preview = useQuery(crewsQuery(runId));
  const [done, setDone] = useState<Crews | null>(null);
  const assign = useCommand({
    run: (_: undefined, key: string) => assignCrews(runId, key),
    invalidates: ["/api/v1/attendance/crews", "/api/v1/employees/import"],
    announce: (r: Crews) => t("importReview.crews.done", { count: r.crews.reduce((n, c) => n + c.joined, 0) }),
    // The pressed button goes with the assignment: focus stays on the card, by its heading.
    onSuccess: (r: Crews) => { setDone(r); focusSoon("import-crews"); },
  });
  // The file names crews this importer may not assign: said, not hidden.
  if (preview.error instanceof ApiError && preview.error.status === 403) {
    return (
      <Card titleId="import-crews" title={t("importReview.crews.list")}>
        <CommandError error={preview.error} read own={() => t("importReview.crews.noGrant")} />
      </Card>
    );
  }
  const shown = done ?? preview.data;
  if (!shown) return <QueryState q={preview} compact failedTitle={t("importReview.crews.readFailed")}>{() => null}</QueryState>;
  if (shown.crews.length === 0 && shown.held.length === 0) return null;
  // Nobody to assign: the held people are all there is to read.
  const nobody = shown.crews.length === 0;
  const joining = shown.crews.reduce((n, c) => n + c.joined, 0);
  const held: Person[] = [...shown.crews.flatMap((c) => c.held), ...shown.held];
  return (
    <Card titleId="import-crews" title={nobody ? t("importReview.crews.list") : t(shown.applied ? "importReview.crews.assigned" : "importReview.crews.title", { count: shown.crews.length })}>
      {!nobody && <Table
        label={t("importReview.crews.list")}
        rows={shown.crews}
        rowId={(c) => `${c.workplace_id}:${c.name}`}
        columns={[
          { header: t("importReview.crews.col.crew"), cell: (c) => c.name },
          { header: t("importReview.crews.col.workplace"), cell: (c) => c.workplace_name },
          { header: t("importReview.crews.col.joining"), type: "num", cell: (c) => fmtNumber(c.joined) },
          { header: t("importReview.crews.col.unchanged"), type: "num", cell: (c) => fmtNumber(c.unchanged) },
          { header: t("importReview.crews.col.action"), cell: (c) => (c.created ? t(shown.applied ? "importReview.crews.made" : "importReview.crews.toMake") : "—") },
        ]}
      />}
      {held.length > 0 && (
        <Table
          label={t("importReview.crews.heldList")}
          rows={held}
          rowId={(p) => `${p.employee_id}:${p.reason}`}
          columns={[
            { header: t("importReview.crews.col.name"), cell: (p) => p.name },
            { header: t("importReview.crews.col.reason"), cell: (p) => (heldAsOwn(p.reason) ? routeLabel(p.reason) : t(`importReview.crews.reason.${p.reason as "crew_unplaced"}`)) },
          ]}
        />
      )}
      {!shown.applied && !nobody && (
        <Toolbar>
          {joining === 0
            ? <DisabledReason control={(p) => <Button {...p} variant="primary">{t("importReview.crews.assign", { count: 0 })}</Button>} reason={t("importReview.crews.noneJoining")} />
            : <Button variant="primary" disabled={assign.isPending} onClick={() => assign.mutate(undefined)}>{t("importReview.crews.assign", { count: joining })}</Button>}
        </Toolbar>
      )}
      <CommandError error={assign.error} />
    </Card>
  );
}
