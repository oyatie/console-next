// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { isMessageId, t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { bindReference, choices, sourceQuery, sources, verifyReference, type ReferenceKind } from "../api";

function displaySource(kind: ReferenceKind, label: string) {
  const key = `consulting.metric.${label}`;
  return kind === "KPI_DEFINITION" && isMessageId(key) ? t(key) : label;
}

export function ReferenceReview({ kind, label, onBound }: {
  kind: ReferenceKind; label: string; onBound: (id: string, label: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const [q, setSearch] = useState("");
  const [offset, setOffset] = useState(0);
  const [id, select] = useState("");
  const metric = kind === "KPI_DEFINITION";
  const query = useQuery({ ...sourceQuery(kind, metric ? "" : q, offset), enabled: open });
  const items = (query.data?.items ?? []).map(item => ({ ...item, label: displaySource(kind, item.label) }))
    .filter(item => !metric || item.label.toLocaleLowerCase().includes(q.trim().toLocaleLowerCase()));
  const source = items.find(item => item.id === id);
  const command = useCommand({ run: bindReference, verify: verifyReference, invalidates: [choices, sources],
    onSuccess: bound => { onBound(bound.id, source?.label ?? label); setOpen(false); select(""); } });
  function page(next: number) { setOffset(next); select(""); }
  if (!open) return <Button onClick={() => setOpen(true)}>{t("consulting.reviewSource", { label })}</Button>;
  return <>
  <fieldset disabled={command.isPending}>
    <legend>{t("consulting.reviewSource", { label })}</legend>
    <Field label={t("consulting.sourceSearch")} required={null}>{p => <TextInput {...p} value={q} onChange={e => { setSearch(e.target.value); page(0); }} />}</Field>
    <QueryState q={query} inline>{data => <>
      <Field label={t("consulting.sourceRevision")} required={null}>{p =>
        <SelectInput {...p} value={id} onChange={e => select(e.target.value)}>
          <option value="">{items.length ? t("consulting.choose") : t("consulting.noOptions")}</option>
          {items.map(item => <option key={item.id} value={item.id}>{item.label} · {item.version}</option>)}
        </SelectInput>}</Field>
      {offset > 0 && <Button onClick={() => page(Math.max(0, offset - 30))}>{t("consulting.prev")}</Button>}
      {data.next_offset !== null && <Button onClick={() => page(data.next_offset!)}>{t("consulting.next")}</Button>}
      <Button disabled={!source} onClick={() => source && command.mutate({ kind, sourceId: source.id, sourceVersion: source.version })}>{t("consulting.bindRevision")}</Button>
    </>}</QueryState>
    <Button onClick={() => setOpen(false)}>{t("consulting.cancelReview")}</Button>
  </fieldset>
  <CommandError error={command.error} />
  </>;
}
