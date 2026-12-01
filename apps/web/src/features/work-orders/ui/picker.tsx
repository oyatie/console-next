// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { Pager } from "../../../ui/pager";
import { QueryState } from "../../../lib/react/query-state";
import { optionsQuery, pageSize, type OptionKind, type OptionRow } from "../api/queries";
export function Picker({
  kind,
  branch = "",
  label,
  current,
  onSelect,
  optional = false,
}: {
  kind: OptionKind;
  branch?: string;
  label: string;
  current?: { id: string; label: string };
  onSelect: (row: OptionRow | undefined) => void;
  optional?: boolean;
}) {
  const [q, search] = useState("");
  const [offset, page] = useState(0);
  const result = useQuery({
    ...optionsQuery(kind, branch, q, offset),
    enabled: kind === "branch" || !!branch,
  });
  if (kind !== "branch" && !branch) return null;
  return (
    <fieldset>
      <legend>{label}</legend>
      <Field label={t("workOps.lookup")} required={false}>
        {(p) => (
          <TextInput
            {...p}
            value={q}
            type="search"
            maxLength={160}
            onChange={(e) => {
              search(e.target.value);
              page(0);
            }}
          />
        )}
      </Field>
      <QueryState q={result}>
        {(list) => (
          <>
            <Field label={label} required={!optional}>
              {(p) => (
                <SelectInput
                  {...p}
                  value={current?.id ?? ""}
                  onChange={(e) => onSelect(list.find((x) => x.id === e.target.value))}
                >
                  <option value="">{t("workOps.select")}</option>
                  {current && !list.some((x) => x.id === current.id) && (
                    <option value={current.id}>{current.label}</option>
                  )}
                  {list.slice(0, pageSize).map((x) => (
                    <option key={x.id} value={x.id}>
                      {x.label}
                    </option>
                  ))}
                </SelectInput>
              )}
            </Field>
            <Pager offset={offset} limit={pageSize} more={list.length > pageSize} onPage={page} />
          </>
        )}
      </QueryState>
    </fieldset>
  );
}
