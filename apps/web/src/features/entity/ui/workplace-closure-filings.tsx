// SPDX-License-Identifier: LicenseRef-Proprietary
import { Toolbar } from "../../../ui/toolbar/toolbar";
import { useState } from "react";
import { DateInput } from "../../../ui/date/date-input";
import { isDate } from "../../../ui/date/days";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { QueryState } from "../../../lib/react/query-state";
import { ExternalLink } from "../../../ui/external-link";
import { Field, TextInput } from "../../../ui/field/field";
import { Button } from "../../../ui/button/button";
import { closureFilingsQuery, updateClosureFiling, type ClosureFiling, type ClosureFilingUpdate } from "../api";
import { EntityError } from "./entity-error";

export function WorkplaceClosureFilings({ workplaceId, closed }: { workplaceId: string; closed: boolean }) {
  const q = useQuery(closureFilingsQuery(workplaceId));
  // Most open workplaces have no filings: a placeholder that then vanished would pull a panel scrolled to its end.
  return <QueryState q={q} compact loading={null}>{({ items }) => {
    if (!closed && !items.length) return null;
    return <section aria-label={t("entityRecordClose.filing.title")}>
      <h3>{t("entityRecordClose.filing.title")}</h3>
      <ul>
        {closed && !items.some(row => !row.withdrawn_at) && <li>{t("entityRecordClose.filing.empty")}</li>}
        {items.map(row => <li key={row.id}><Filing workplaceId={workplaceId} row={row} /></li>)}
      </ul>
    </section>;
  }}</QueryState>;
}

function Filing({ workplaceId, row }: { workplaceId: string; row: ClosureFiling }) {
  const [reference, setReference] = useState("");
  const [invalidDue, setInvalidDue] = useState(false);
  const [due, setDue] = useState(row.confirmed_due_on ?? "");
  const command = useCommand({
    run: (input: ClosureFilingUpdate, key: string) => updateClosureFiling(key, workplaceId, input),
    invalidates: ["/api/v1/workplaces"],
    awaitFirstRead: true,
    announce: () => t("entityRecordClose.filing.saved"),
  });
  const submit = (action: ClosureFilingUpdate["action"]) => command.mutate({
    filing_id: row.id, expected_version: row.version, action,
    ...(action === "CONFIRM_DEADLINE" ? { due_on: due } : {}),
    ...(["FILED", "NOT_REQUIRED"].includes(action) ? { evidence_reference: reference.trim() } : {}),
  });
  const editable = !row.resolution && !row.withdrawn_at;
  return <article className="panel">
    <h4>{t(`entityRecordClose.filing.${row.kind}`)}</h4>
    <dl>
      <dt>{t("entityRecordClose.filing.closure")}</dt><dd>{fmtDate(row.closed_on)}</dd>
      <dt>{t("entityRecordClose.filing.owner")}</dt><dd>{row.owner_name ?? t("entityRecordClose.filing.management")}</dd>
      <dt>{t("entityRecordClose.filing.source")}</dt>
      <dd><ExternalLink href={row.source_url}>{t(`entityRecordClose.filing.rule.${row.kind}`)}</ExternalLink></dd>
      {row.confirmed_due_on && <><dt>{t("entityRecordClose.filing.date")}</dt><dd>{fmtDate(row.confirmed_due_on)}</dd></>}
      {row.withdrawn_at && <><dt>{t("entityRecordClose.filing.archived")}</dt><dd>{fmtDateTime(row.withdrawn_at)}</dd></>}
      {row.resolution && <><dt>{t(`entityRecordClose.filing.result.${row.resolution}`)}</dt><dd>{row.evidence_reference} · {fmtDateTime(row.resolved_at)}</dd></>}
    </dl>
    {editable && <fieldset disabled={command.isPending} className="stack">
      <legend>{t("entityRecordClose.filing.actions")}</legend>
      <Button variant="ghost" onClick={() => submit("CLAIM")}>{t("entityRecordClose.filing.claim")}</Button>
      {!row.kind.startsWith("NTS_") && <div>
        <Field label={t("entityRecordClose.filing.date")} required>{props =>
          <DateInput {...props} label={t("entityRecordClose.filing.date")} min={row.closed_on} value={due} onDraftChange={setDue} onChange={setDue} onInvalid={setInvalidDue} />}</Field>
        <Button variant="ghost" disabled={invalidDue || !isDate(due) || due < row.closed_on || due === row.confirmed_due_on} onClick={() => submit("CONFIRM_DEADLINE")}>{t("entityRecordClose.filing.confirm")}</Button>
      </div>}
      <label>{t("entityRecordClose.filing.reference")} <TextInput maxLength={200} value={reference} onChange={e => setReference(e.target.value)} /></label>
      <Toolbar>
        <Button disabled={!reference.trim()} onClick={() => submit("FILED")}>{t("entityRecordClose.filing.record")}</Button>
        <Button variant="ghost" disabled={!reference.trim()} onClick={() => submit("NOT_REQUIRED")}>{t("entityRecordClose.filing.exempt")}</Button>
      </Toolbar>
      <EntityError error={command.error} />
    </fieldset>}
  </article>;
}
