// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { useState } from "react";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { Button } from "../../../ui/button/button";
import { Picker } from "./picker";
import { code } from "../present";
import { emptyLine, costs, type Task, type Line, type Person } from "../domain/forms";
import type { OptionRow } from "../api/queries";
export function PlanItems({ branch, tasks, set }: { branch: string; tasks: Task[]; set: (a: Task[]) => void }) {
  const [selected, pick] = useState<OptionRow>();
  const [text, write] = useState("");
  return (
    <>
      <Picker kind="plan_order" branch={branch} label={t("workOps.order")} current={selected} onSelect={pick} />
      <Field required label={t("workOps.task")}>
        {(p) => <TextInput {...p} value={text} maxLength={2000} onChange={(e) => write(e.target.value)} />}
      </Field>
      <Button
        disabled={!selected || !text.trim() || tasks.some((x) => x.id === selected.id)}
        onClick={() => {
          if (selected) {
            set([...tasks, { id: selected.id, label: selected.label, description: text.trim() }]);
            pick(undefined);
            write("");
          }
        }}
      >
        {t("workOps.addLine")}
      </Button>
      <ul>
        {tasks.map((row) => (
          <li key={row.id}>
            {row.label} · {row.description}{" "}
            <Button onClick={() => set(tasks.filter((x) => x !== row))}>{t("workOps.remove")}</Button>
          </li>
        ))}
      </ul>
    </>
  );
}
export function Secondaries({
  branch,
  people,
  set,
  primary,
}: {
  branch: string;
  people: Person[];
  set: (p: Person[]) => void;
  primary: string;
}) {
  return (
    <>
      <Picker
        kind="mechanic"
        optional
        branch={branch}
        label={t("workOps.secondary")}
        onSelect={(x) => {
          if (x && x.id !== primary && !people.some((a) => a.id === x.id)) set([...people, x]);
        }}
      />
      <ul>
        {people.map((p) => (
          <li key={p.id}>
            {p.label} <Button onClick={() => set(people.filter((x) => x !== p))}>{t("workOps.remove")}</Button>
          </li>
        ))}
      </ul>
    </>
  );
}
export function CostLines({ lines, set }: { lines: Line[]; set: (a: Line[]) => void }) {
  const patch = (i: number, update: Partial<Line>) => set(lines.map((l, j) => (i === j ? { ...l, ...update } : l)));
  return (
    <>
      {lines.map((line, i) => (
        <fieldset key={i}>
          <legend>
            {t("workOps.settlement")} {i + 1}
          </legend>
          <Field required label={t("workOps.lineKind")}>
            {(p) => (
              <SelectInput
                {...p}
                value={line.kind}
                onChange={(e) => patch(i, { kind: costs.find((x) => x === e.target.value) ?? "OTHER" })}
              >
                {costs.map((x) => (
                  <option key={x} value={x}>
                    {code(x)}
                  </option>
                ))}
              </SelectInput>
            )}
          </Field>
          {(
            [
              ["label", "lineName"],
              ["amount", "amount"],
              ["reference", "reference"],
            ] as const
          ).map(([key, label]) => (
            <Field key={key} label={t(`workOps.${label}`)} required={key !== "reference"}>
              {(p) => (
                <TextInput
                  {...p}
                  type={key === "amount" ? "number" : "text"}
                  min={key === "amount" ? 0 : undefined}
                  value={line[key]}
                  onChange={(e) => patch(i, { [key]: e.target.value })}
                />
              )}
            </Field>
          ))}
          {lines.length > 1 && (
            <Button onClick={() => set(lines.filter((_, j) => j !== i))}>{t("workOps.remove")}</Button>
          )}
        </fieldset>
      ))}
      <Button onClick={() => set([...lines, emptyLine()])}>{t("workOps.addLine")}</Button>
    </>
  );
}
