// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { SEARCH_DEBOUNCE_MS } from "../../../lib/freshness";
import { CommandError } from "../../../lib/react/command-error";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { TextArea } from "../../../ui/field/text-area";
import { Pager } from "../../../ui/pager";
import { ServerPicker } from "../../../ui/server-picker/server-picker";
import { categories, priorities, opts, type Intake, type Choice, type ChoiceKind } from "../api";

export function RequestFields({
  value,
  set,
  contact,
  busy,
}: {
  value: Intake;
  set: (next: Intake) => void;
  contact: boolean;
  busy: boolean;
}) {
  return (
    <>
      <Field label={t("desk.subject")} required>
        {(p) => (
          <TextInput
            {...p}
            maxLength={200}
            value={value.title}
            disabled={busy}
            onChange={(e) => set({ ...value, title: e.target.value })}
          />
        )}
      </Field>
      <Field label={t("desk.body")} required>
        {(p) => (
          <TextArea
            {...p}
            maxLength={8000}
            value={value.body}
            disabled={busy}
            onChange={(e) => set({ ...value, body: e.target.value })}
          />
        )}
      </Field>
      <Field label={t("desk.category")} required>
        {(p) => (
          <SelectInput
            {...p}
            value={value.category}
            disabled={busy}
            onChange={(e) => {
              const category = categories.find((c) => c === e.target.value);
              if (category) set({ ...value, category });
            }}
          >
            {categories.map((c) => (
              <option value={c} key={c}>
                {t(`desk.category.${c}`)}
              </option>
            ))}
          </SelectInput>
        )}
      </Field>
      <Field label={t("desk.priority")} required>
        {(p) => (
          <SelectInput
            {...p}
            value={value.priority}
            disabled={busy}
            onChange={(e) => {
              const priority = priorities.find((c) => c === e.target.value);
              if (priority) set({ ...value, priority });
            }}
          >
            {priorities.map((c) => (
              <option value={c} key={c}>
                {t(`desk.priority.${c}`)}
              </option>
            ))}
          </SelectInput>
        )}
      </Field>
      {contact && (
        <>
          <Field label={t("desk.name")} required>
            {(p) => (
              <TextInput
                {...p}
                maxLength={200}
                value={value.requester_name}
                disabled={busy}
                onChange={(e) => set({ ...value, requester_name: e.target.value })}
              />
            )}
          </Field>
          <Field label={t("desk.contact")} required>
            {(p) => (
              <TextInput
                {...p}
                maxLength={200}
                value={value.requester_contact}
                disabled={busy}
                onChange={(e) => set({ ...value, requester_contact: e.target.value })}
              />
            )}
          </Field>
        </>
      )}
    </>
  );
}
export function OptionField({
  kind,
  branch,
  site,
  chosen,
  select,
  busy,
}: {
  kind: ChoiceKind;
  branch?: string;
  site?: string;
  chosen: Choice | null;
  select: (c: Choice | null) => void;
  busy: boolean;
}) {
  const [text, setText] = useState(chosen?.label ?? ""),
    [needle, search] = useState(""),
    [offset, page] = useState(0);
  useEffect(() => {
    const timer = setTimeout(() => search(text.trim()), SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [text]);
  const enabled = kind === "branch" || (!!branch && (kind !== "work_order" || !!site));
  const q = useQuery({ ...opts(kind, branch, site, needle, offset), enabled });
  const result = needle === text.trim() ? (q.data?.items ?? []) : [];
  const options = chosen && !result.some((c) => c.id === chosen.id) ? [chosen, ...result] : result;
  const label = t(`desk.option.${kind}`);
  return (
    <>
      <ServerPicker
        label={label}
        group={label}
        readOnly={busy}
        query={text}
        onQueryChange={(v) => {
          setText(v);
          page(0);
        }}
        disabledReason={!enabled ? t(kind === "work_order" ? "desk.chooseSite" : "desk.chooseBranch") : undefined}
        value={chosen?.id ?? null}
        options={options.map((v) => ({ id: v.id, name: v.label }))}
        onChange={(id) => select(options.find((c) => c.id === id) ?? null)}
        loading={q.isFetching || needle !== text.trim()}
        readError={q.isError ? <CommandError read error={q.error} /> : undefined}
        empty={t("desk.noChoices")}
      />
      {enabled && !busy && !chosen && (
        <Pager offset={offset} limit={25} more={q.data?.next_offset != null} onPage={page} />
      )}
    </>
  );
}

export function DeskSelect<T extends string>(props: {
  label: string;
  options: readonly T[];
  value?: T;
  disabled: boolean;
  select: (value?: T) => void;
  name: (value: T) => string;
}) {
  return (
    <Field required label={props.label}>
      {(field) => (
        <SelectInput
          {...field}
          disabled={props.disabled}
          value={props.value ?? ""}
          onChange={(e) => props.select(props.options.find((option) => option === e.target.value))}
        >
          <option value="">{t("desk.choose")}</option>
          {props.options.map((option) => (
            <option value={option} key={option}>
              {props.name(option)}
            </option>
          ))}
        </SelectInput>
      )}
    </Field>
  );
}
