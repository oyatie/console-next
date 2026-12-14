import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { assignCrews, crewsQuery } from "../api";
import type { ImportCrews as Crews } from "../domain/contract";

type Person = Crews["held"][number];

/**
 * The crews the file names, after apply and on their own confirmation: each person joins the crew of that name at
 * the workplace they are placed at, from today. Crews a workplace lacks are made there; someone already in another
 * crew is held and listed. Nothing shows when the file names no crew.
 */
export function ImportCrews({ runId }: { runId: string }) {
  const preview = useQuery(crewsQuery(runId));
  const [done, setDone] = useState<Crews | null>(null);
  const assign = useCommand({
    run: (_: undefined, key: string) => assignCrews(runId, key),
    invalidates: ["/api/v1/attendance/crews", "/api/v1/employees/import"],
    announce: (r: Crews) => t("importReview.crews.done", { count: r.crews.reduce((n, c) => n + c.joined, 0) }),
    onSuccess: (r: Crews) => setDone(r),
  });
  const shown = done ?? preview.data;
  if (!shown || (shown.crews.length === 0 && shown.held.length === 0)) return null;
  const joining = shown.crews.reduce((n, c) => n + c.joined, 0);
  const held: Person[] = [...shown.crews.flatMap((c) => c.held), ...shown.held];
  return (
    <Card titleId="import-crews" title={t("importReview.crews.title", { count: shown.crews.length })}>
      <p className="muted">{t(shown.applied ? "importReview.crews.applied" : "importReview.crews.why")}</p>
      <ul aria-label={t("importReview.crews.list")}>
        {shown.crews.map((c) => (
          <li key={`${c.workplace_id}:${c.name}`}>
            {t("importReview.crews.crew", { name: c.name, workplace: c.workplace_name, joined: c.joined, unchanged: c.unchanged })}
            {c.created && <> · {t(shown.applied ? "importReview.crews.made" : "importReview.crews.toMake")}</>}
          </li>
        ))}
      </ul>
      {held.length > 0 && (
        <>
          <p>{t("importReview.crews.held", { count: held.length })}</p>
          <ul aria-label={t("importReview.crews.heldList")}>
            {held.map((p) => <li key={`${p.employee_id}:${p.reason}`}>{p.name} · {t(`importReview.crews.reason.${p.reason as "crew_unplaced"}`)}</li>)}
          </ul>
        </>
      )}
      {!shown.applied && (
        <Button variant="primary" disabled={joining === 0 || assign.isPending} onClick={() => assign.mutate(undefined)}>
          {t("importReview.crews.assign", { count: joining })}
        </Button>
      )}
      <CommandError error={assign.error} />
    </Card>
  );
}
