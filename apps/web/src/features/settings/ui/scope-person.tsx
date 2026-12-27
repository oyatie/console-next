// SPDX-License-Identifier: LicenseRef-Proprietary
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { get } from "../../../lib/query";
import { readFailureText } from "../../../lib/refusal";
import { personLabel } from "../../../reference/person/present";
import { personOption } from "../../../reference/person/ui/person-option";
import { ServerPicker } from "../../../ui/server-picker/server-picker";

export type ScopedPerson = { id: string; label: string };

/** The narrowest scope of a setting, one employee: searched by name or employee number, since a list would hold everyone. */
export function ScopePerson({ text, onText, value, onChange }: {
  text: string;
  onText: (text: string) => void;
  value: ScopedPerson | null;
  onChange: (person: ScopedPerson | null) => void;
}) {
  const search = text.trim();
  const found = useQuery({
    ...get("/api/v1/employees", { params: { query: { search, status: ["ACTIVE", "ON_LEAVE"], limit: 20 } } }),
    enabled: search !== "",
    placeholderData: keepPreviousData,
    retry: false,
  });
  const people = search ? (found.data?.items ?? []) : [];
  return (
    <ServerPicker
      label={t("settingsHub.workplace.person")}
      placeholder={t("settingsHub.workplace.personPlaceholder")}
      query={text}
      onQueryChange={(typed) => {
        onText(typed);
        if (!typed.trim()) onChange(null);
      }}
      options={people.map((person) => ({ ...personOption(person, people), context: person.org_unit ?? undefined }))}
      value={value?.id ?? null}
      onChange={(id) => {
        const person = people.find((p) => p.id === id);
        if (!person) return onChange(null);
        const label = personLabel(person, people);
        onChange({ id: person.id, label: label.sameName ? label.text : label.name });
        onText(person.name);
      }}
      group={t("settingsHub.approver.group")}
      loading={found.isFetching}
      total={found.data?.total}
      readError={found.error ? readFailureText(found.error) : undefined}
      empty={t("settingsHub.approver.none")}
    />
  );
}
