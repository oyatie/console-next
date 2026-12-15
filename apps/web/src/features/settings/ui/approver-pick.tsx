// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { readFailureText } from "../../../lib/refusal";
import { personOption } from "../../../reference/person/ui/person-option";
import { ServerPicker } from "../../../ui/server-picker/server-picker";
import { approverQuery, approverSearchQuery } from "../api";

/** Picks a user account by name or employee number; a saved pick the first page does not hold is read and named. */
export function ApproverPick({
  label,
  value,
  onChange,
  hideLabel,
  readOnly,
}: {
  label: string;
  value: string | null;
  onChange: (id: string | null) => void;
  hideLabel?: boolean;
  readOnly?: boolean;
}) {
  const [typed, setTyped] = useState<string | null>(null);
  const search = (typed ?? "").trim();
  const found = useQuery({ ...approverSearchQuery(search), placeholderData: keepPreviousData, retry: false });
  const people = found.data?.items ?? [];
  const listed = people.find((p) => p.id === value);
  const saved = useQuery({ ...approverQuery(value ?? ""), enabled: value != null && !listed && typed === null });
  const options = people.map((p) => personOption(p, people));
  if (value != null && !listed) {
    options.unshift(saved.data ? personOption(saved.data, [saved.data]) : { id: value, name: t("settingsHub.approver.saved") });
  }
  return (
    <ServerPicker
      label={label}
      hideLabel={hideLabel}
      readOnly={readOnly}
      // Until the user types, the field shows the saved person's name.
      query={typed ?? (listed ?? saved.data)?.display_name ?? ""}
      onQueryChange={setTyped}
      options={options}
      value={value}
      onChange={onChange}
      group={t("settingsHub.approver.group")}
      loading={found.isFetching || saved.isFetching}
      readError={found.error ? readFailureText(found.error) : undefined}
      empty={t("settingsHub.approver.none")}
    />
  );
}
