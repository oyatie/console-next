// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { SettingsViewsNav } from "../../../shell/settings-nav";
import { useSettingsViews } from "../../../shell/use-settings-views";
import { Button, Form } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { EmptyState } from "../../../ui/empty-state";
import { Field, TextInput } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { StatRow } from "../../../ui/key-value/key-value";
import { FormSection } from "../../../ui/patterns/form-section";
import { SettingsPattern } from "../../../ui/patterns/settings";
import { Table, type Column } from "../../../ui/table";
import { addRosterField, rosterFieldsQuery, updateRosterField, type RosterField, type RosterFieldInput } from "../api";
import sf from "./settings-form.module.css";

const READS = ["/api/v1/roster-fields"] as const;
const TYPES = ["TEXT", "INTEGER", "DECIMAL", "DATE", "CHOICE"] as const;
const SECTIONS = ["PERSONAL", "JOB"] as const;
const LABEL_MAX = 60;
const lines = (text: string) => text.split("\n").map(line => line.trim()).filter(Boolean);

function DeniedNotice() {
  return <p role="status">{t("rosterFields.denied")}</p>;
}

/**
 * The fields a company adds to its personnel card: each has a name, a value type, the card section it shows in and,
 * for a choice, its options. A field is retired rather than deleted so the values already kept stay readable. Who may
 * change the list is the server's verdict (`can_manage`).
 */
export function RosterFieldsPage() {
  const fields = useQuery(rosterFieldsQuery);
  const navItems = useSettingsViews();
  const [editingId, setEditingId] = useState<string | null>(null);
  // Who may change the list is the server's verdict on this user.
  const manage = fields.data?.can_manage === true;
  const columns: Column<RosterField>[] = [
    { header: t("rosterFields.col.label"), cell: x => x.label, card: "title" },
    { header: t("rosterFields.col.type"), cell: x => t(`rosterFields.type.${x.value_type as typeof TYPES[number]}`), card: "fact", fit: true },
    { header: t("rosterFields.col.section"), cell: x => t(`rosterFields.section.${x.section as typeof SECTIONS[number]}`), fit: true },
    { header: t("rosterFields.col.choices"), cell: x => x.choices.map(c => c.label).join(" · ") },
    { header: t("rosterFields.col.state"), cell: x => t(x.active ? "rosterFields.active" : "rosterFields.retired"), fit: true },
    ...(manage ? [{ header: t("rosterFields.col.actions"), cell: (x: RosterField) => <Actions x={x} onEdit={entry => setEditingId(entry.id)} />, fit: true, card: "action" as const }] : []),
  ];
  const editingField = fields.data?.items.find(item => item.id === editingId) ?? null;

  return (
    <SettingsPattern
      q={fields}
      head={{
        title: t("rosterFields.title"),
        tools: <Link to="/people" search={{}} className={buttonClass("secondary", { size: "sm" })}>{t("people.title")}</Link>,
      }}
      views={navItems.length > 0 ? <SettingsViewsNav items={navItems} current="/people/roster-fields" /> : undefined}
      summary={
        fields.data ? (
          <StatRow
            label={t("rosterFields.title")}
            items={[
              { key: "total", label: t("rosterFields.list"), value: fmtNumber(fields.data.items.length) },
              { key: "active", label: t("rosterFields.active"), value: fmtNumber(fields.data.items.filter(x => x.active).length), tone: "ok" },
              { key: "retired", label: t("rosterFields.retired"), value: fmtNumber(fields.data.items.filter(x => !x.active).length), tone: "muted" },
            ]}
          />
        ) : undefined
      }
      panel={
        fields.data ? (
          <>
            {manage ? <AddField /> : <FormSection><DeniedNotice /></FormSection>}
            <Card title={t("rosterFields.list")} flush={fields.data.items.length > 0}>
              {fields.data.items.length ? (
                <Table mobileLayout="cards" label={t("rosterFields.list")} rows={fields.data.items} rowId={x => x.id} columns={columns} />
              ) : (
                <EmptyState title={t("rosterFields.none.title")} reason={t(manage ? "rosterFields.none.manage" : "rosterFields.none.read")} />
              )}
            </Card>
          </>
        ) : null
      }
      record={
        manage && editingField
          ? {
              id: `edit-${editingField.id}`,
              label: t("rosterFields.edit.title", { label: editingField.label }),
              title: t("rosterFields.edit.title", { label: editingField.label }),
              onClose: () => setEditingId(null),
              returnFocus: () => document.getElementById(`rf-edit-${editingField.id}`),
              children: <FormSection><Edit key={editingField.id} x={editingField} onClose={() => setEditingId(null)} /></FormSection>,
            }
          : undefined
      }
      statusSegments={
        fields.data
          ? [
              { id: "scope", tone: "strong", content: t("rosterFields.title") },
              { id: "count", content: fmtNumber(fields.data.items.length) },
            ]
          : undefined
      }
    />
  );
}

function AddField() {
  const [label, setLabel] = useState("");
  const [type, setType] = useState<RosterFieldInput["value_type"] | null>(null);
  const [section, setSection] = useState<RosterFieldInput["section"] | null>(null);
  const [choices, setChoices] = useState("");
  const [tried, setTried] = useState(false);
  const choice = type === "CHOICE";
  const run = useCommand({
    run: () => addRosterField({ label: label.trim(), value_type: type!, section: section!, ...(choice ? { choices: lines(choices).map(l => ({ label: l })) } : {}) }),
    invalidates: READS,
    onSuccess: () => (setLabel(""), setChoices(""), setTried(false)),
  });
  const missing = !label.trim() || !type || !section || (choice && !lines(choices).length);
  return <>
    {run.isSuccess && <p role="status">{t("rosterFields.added", { label: run.data.label })}</p>}
    <Card title={t("rosterFields.add")} titleId="roster-fields-add"><Form className={`form ${sf.narrowFields}`} aria-labelledby="roster-fields-add" noValidate onSubmit={() => { setTried(true); if (!missing) run.mutate(undefined); }}>
      <Field label={t("rosterFields.col.label")} required error={tried && !label.trim() ? t("rosterFields.label.missing") : undefined}>
        {p => <TextInput {...p} value={label} maxLength={LABEL_MAX} onChange={e => (run.reset(), setLabel(e.target.value))} />}
      </Field>
      <ChoiceField label={t("rosterFields.col.type")} required options={TYPES.map(v => ({ value: v, label: t(`rosterFields.type.${v}`) }))} value={type} onChange={v => (run.reset(), setType(v))} error={tried && !type ? t("rosterFields.type.missing") : undefined} />
      <ChoiceField label={t("rosterFields.col.section")} required options={SECTIONS.map(v => ({ value: v, label: t(`rosterFields.section.${v}`) }))} value={section} onChange={v => (run.reset(), setSection(v))} error={tried && !section ? t("rosterFields.section.missing") : undefined} />
      {choice && <Field label={t("rosterFields.choices")} required error={tried && !lines(choices).length ? t("rosterFields.choices.missing") : undefined}>
        {p => <TextArea {...p} rows={4} value={choices} onChange={e => setChoices(e.target.value)} />}
      </Field>}
      <CommandError error={run.error} />
      <div className="form__actions"><Button type="submit" variant="primary" aria-disabled={run.isPending || undefined}>{t("rosterFields.add.commit")}</Button></div>
    </Form></Card>
  </>;
}

/** Rename, add options (existing ones are never removed), or retire and restore. */
function Actions({ x, onEdit }: { x: RosterField; onEdit: (x: RosterField) => void }) {
  const toggle = useCommand({ run: () => updateRosterField(x.id, { active: !x.active }), invalidates: READS });
  const toggleKey = x.active ? "retire" : "restore";
  return <>
    <Button
      id={`rf-edit-${x.id}`}
      size="sm"
      variant="ghost"
      aria-label={t("rosterFields.edit", { label: x.label })}
      onClick={() => onEdit(x)}
    >
      {t("rosterFields.action.edit")}
    </Button>
    <Button
      size="sm"
      variant="ghost"
      aria-label={t(`rosterFields.${toggleKey}`, { label: x.label })}
      onClick={() => toggle.mutate(undefined)}
      aria-disabled={toggle.isPending || undefined}
    >
      {t(`rosterFields.action.${toggleKey}`)}
    </Button>
    <CommandError error={toggle.error} />
  </>;
}

function Edit({ x, onClose }: { x: RosterField; onClose: () => void }) {
  const [label, setLabel] = useState(x.label);
  const [more, setMore] = useState("");
  const [tried, setTried] = useState(false);
  const run = useCommand({
    run: () => updateRosterField(x.id, {
      ...(label.trim() !== x.label ? { label: label.trim() } : {}),
      ...(lines(more).length ? { choices: [...x.choices, ...lines(more).map(l => ({ label: l }))] } : {}),
    }),
    invalidates: READS, settle: true, onSuccess: onClose,
  });
  return <Form aria-label={t("rosterFields.edit.title", { label: x.label })} noValidate onSubmit={() => { setTried(true); if (label.trim()) run.mutate(undefined); }}>
    <Field label={t("rosterFields.col.label")} required error={tried && !label.trim() ? t("rosterFields.label.missing") : undefined}>
      {p => <TextInput {...p} value={label} maxLength={LABEL_MAX} onChange={e => setLabel(e.target.value)} />}
    </Field>
    {x.value_type === "CHOICE" && <Field label={t("rosterFields.choices.more")} required={false}>
      {p => <TextArea {...p} rows={3} value={more} onChange={e => setMore(e.target.value)} />}
    </Field>}
    <CommandError error={run.error} />
    <Button variant="ghost" onClick={onClose}>{t("composer.dismiss")}</Button>
    <Button type="submit" variant="primary" aria-disabled={run.isPending || undefined}>{t("rosterFields.edit.commit")}</Button>
  </Form>;
}
