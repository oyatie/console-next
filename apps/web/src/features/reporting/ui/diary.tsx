// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { Button } from "../../../ui/button/button";
import { DateField } from "../../../ui/date/date-field";
import { KeyValue } from "../../../ui/key-value/key-value";
import { ListRecord } from "../../../ui/patterns/list-record";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { diaryQuery, type Diary } from "../api";
import { DiaryEditor } from "./diary-editor";

export function WorkDiary() {
  const today = todayKst();
  const [date, setDate] = useState(today);
  const [input, setInput] = useState(date);
  const [invalid, setInvalid] = useState(false);
  const [editor, open] = useState<{ original: Diary; confirm: boolean }>();
  const query = useQuery(diaryQuery(date));
  const row = query.data;
  return <ListRecord q={query} head={{ title: t("reports.diary"), titleId: "work-diary",
    actions: input === date && !invalid && row?.status === "DRAFT" && <>
      <Button onClick={() => open({ original: row, confirm: false })}>{t("reports.edit")}</Button>
      <Button onClick={() => open({ original: row, confirm: true })}>{t("reports.confirm")}</Button></> }}
    find={<DateField label={t("reports.date")} today={today} required onInvalid={setInvalid} value={input} onChange={(next, entered) => { setInput(next); if (next && entered) setDate(next); }} />}
    list={row && <><KeyValue label={row.date} items={[
      { key: "status", label: t("reports.status"), value: row.status === "DRAFT" ? t("reports.draft") : t("reports.confirmed") },
      ...(row.confirmed_at ? [{ key: "at", label: t("reports.confirmedAt"), value: fmtDateTime(row.confirmed_at) }] : []),
      { key: "previous", label: t("reports.previous"), value: row.body.previous_results || t("reports.noText") },
      { key: "plans", label: t("reports.plans"), value: row.body.today_plans || t("reports.noText") }]} />
      <RecordPaneSection title={t("reports.urgent")}>{row.body.urgent_actions.length ? row.body.urgent_actions.map((a, index) =>
        <KeyValue key={index} label={a.site_name || a.management_no} items={[
          { key: "site", label: t("reports.site"), value: a.site_name }, { key: "number", label: t("reports.number"), value: a.management_no },
          { key: "diagnosis", label: t("reports.diagnosis"), value: a.diagnosis }, { key: "action", label: t("reports.action"), value: a.action_taken }]} />)
        : t("reports.noUrgent")}</RecordPaneSection>
      {row.body.source_notes.length > 0 && <KeyValue label={t("reports.notes")} items={row.body.source_notes.map((item, i) => ({
        key: String(i), label: item.source_domain, value: item.reason,
      }))} />}</>}
    overlays={editor && <DiaryEditor original={editor.original} confirm={editor.confirm} onClose={() => open(undefined)} />} />;
}
