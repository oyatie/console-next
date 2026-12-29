// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { DateInput } from "../../../ui/date/date-input";
import { SelectInput } from "../../../ui/field/select-input";
import { TextInput } from "../../../ui/field/text-input";
import { Muted } from "../../../ui/muted/muted";
import { FigureInput } from "../../../ui/number-field/whole-input";
import { FieldMark, FieldRow } from "../../../ui/record/field-row";
import { putEmployeeRosterFields, type EmployeeRosterFieldValue } from "../api/roster-fields";
import type { Card } from "./use-card";
import s from "./card.module.css";

function displayValue(item: EmployeeRosterFieldValue): string | null {
  if (item.value_type === "CHOICE") {
    return item.value_choice_label ?? item.choices.find((c) => c.id === item.value_choice_id)?.label ?? null;
  }
  if (!item.value_text) return null;
  return item.value_type === "DATE" ? fmtDate(item.value_text) : item.value_text;
}

function CustomFieldEditor({
  employeeId,
  item,
  onDone,
}: {
  employeeId: string;
  item: EmployeeRosterFieldValue;
  onDone: () => void;
}) {
  const [text, setText] = useState(item.value_text ?? "");
  const [choiceId, setChoiceId] = useState(item.value_choice_id ?? "");
  const save = useCommand({
    run: () =>
      putEmployeeRosterFields(employeeId, [
        item.value_type === "CHOICE"
          ? { field_id: item.field_id, value_choice_id: choiceId || null }
          : { field_id: item.field_id, value_text: text.trim() || null },
      ]),
    invalidates: ["/api/v1/employees"],
    announce: () => t("people.customFields.saved", { label: item.label }),
    onSuccess: onDone,
  });

  const activeChoices = item.choices;
  return (
    <div className={s.customEdit}>
      <div className={s.rowInputs}>
        {item.value_type === "CHOICE" ? (
          <SelectInput aria-label={item.label} value={choiceId} onChange={(e) => setChoiceId(e.currentTarget.value)}>
            <option value="">{t("people.customFields.unset")}</option>
            {activeChoices.map((ch) => (
              <option key={ch.id} value={ch.id}>
                {ch.label}
              </option>
            ))}
          </SelectInput>
        ) : item.value_type === "DATE" ? (
          <DateInput label={item.label} value={text} onChange={setText} />
        ) : item.value_type === "INTEGER" || item.value_type === "DECIMAL" ? (
          <FigureInput aria-label={item.label} inputMode={item.value_type === "INTEGER" ? "numeric" : "decimal"} value={text} onChange={(e) => setText(e.currentTarget.value)} />
        ) : (
          <TextInput
            aria-label={item.label}
            value={text}
            onChange={(e) => setText(e.currentTarget.value)}
          />
        )}
      </div>
      <div className={s.rowFoot}>
        <Button size="sm" variant="primary" pending={save.isPending} onClick={() => save.mutate(undefined)}>
          {t("people.customFields.save")}
        </Button>
        <Button size="sm" variant="ghost" disabled={save.isPending} onClick={onDone}>
          {t("common.cancel")}
        </Button>
      </div>
      <CommandError error={save.error} />
    </div>
  );
}

/** Custom roster field values belonging to one employee card section (PERSONAL or JOB). */
export function RosterFieldSection({ c, section }: { c: Card; section: "PERSONAL" | "JOB" }) {
  const [editingId, setEditingId] = useState<string | null>(null);
  const data = c.rosterFields?.data;
  if (!data) return null;
  const items = data.items.filter((x) => x.section === section && (x.active || x.value_text !== null || x.value_choice_id !== null));
  if (items.length === 0) return null;

  const canEdit = data.can_edit && c.editable;
  return (
    <>
      {items.map((item) => {
        const shown = displayValue(item);
        const editing = editingId === item.field_id;
        return (
          <FieldRow
            key={item.field_id}
            id={`f-rf-${item.field_id}`}
            label={item.label}
            mark={
              canEdit && item.active && !editing ? (
                <FieldMark kind="inline" field={item.label} onPress={() => setEditingId(item.field_id)} />
              ) : undefined
            }
          >
            {editing ? (
              <CustomFieldEditor employeeId={c.e.id} item={item} onDone={() => setEditingId(null)} />
            ) : shown ? (
              <bdi>{shown}</bdi>
            ) : (
              <Muted>{t("empCard.none")}</Muted>
            )}
          </FieldRow>
        );
      })}
    </>
  );
}
