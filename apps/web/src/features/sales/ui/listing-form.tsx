// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { TextArea } from "../../../ui/field/text-area";
import { Composer } from "../../../ui/composer/composer";
import { Field, TextInput } from "../../../ui/field/field";
import { MoneyField, NumberField } from "../../../ui/number-field/number-field";
import { createListing, listingPath, updateListing, type Listing, type ListingInput } from "../api";
import { changedFields, draftFrom, listingInput, maximum, numbers, optionalText } from "../domain/listing-input";
import { Choice } from "./choice";
import { conditions, internalStatuses, kinds, types } from "../domain/choices";

export function ListingForm({
  row,
  close,
  done,
}: {
  row?: Listing;
  close: () => void;
  done: (message: string) => void;
}) {
  const [initial] = useState(() => draftFrom(row));
  const [d, set] = useState(initial);
  const input = listingInput(d);
  const before = listingInput(initial);
  const delta = before && input ? changedFields(before, input) : undefined;
  const command = useCommand({
    run: async (body: ListingInput, key: string) => {
      if (row && before) await updateListing(row.id, changedFields(before, body), key);
      else await createListing(body, key);
    },
    invalidates: [listingPath],
    awaitFirstRead: true,
    onSuccess: () => {
      done(t("sales.saved", { name: d.model_name }));
      close();
    },
  });
  return (
    <Composer
      open
      title={t(row ? "sales.edit" : "sales.create")}
      kicker={row?.model_name}
      action={{ kind: "salesListing", mode: row ? "change" : "record" }}
      pending={command.isPending}
      dirty={JSON.stringify(initial) !== JSON.stringify(d)}
      error={command.error}
      notice={<CommandError error={command.error} />}
      onClose={close}
      incomplete={!input || Boolean(row && (!delta || !Object.keys(delta).length))}
      onSubmit={() => {
        if (input && !command.isPending) command.mutate(input);
      }}
    >
      <Field label={t("sales.field.model_name")} required>
        {(p) => (
          <TextInput
            {...p}
            maxLength={200}
            value={d.model_name}
            onChange={(e) => set({ ...d, model_name: e.target.value })}
          />
        )}
      </Field>
      <Choice
        label="sales.field.kind"
        values={kinds}
        value={d.kind}
        change={(v) => v && set({ ...d, kind: v })}
      />
      <Choice
        label="sales.field.condition"
        values={conditions}
        value={d.condition}
        change={(v) => v && set({ ...d, condition: v })}
      />
      <Choice
        label="sales.field.listing_type"
        values={types}
        value={d.listing_type}
        change={(v) => v && set({ ...d, listing_type: v })}
      />
      <Choice
        label="sales.field.status"
        values={internalStatuses(row?.status)}
        value={d.status}
        change={(v) => v && set({ ...d, status: v })}
      />
      {numbers.map((f) => (
        <Field key={f} label={t(`sales.field.${f}`)} required={f === "sort_weight"}>
          {(p) =>
            f === "price_won" ? (
              <MoneyField
                {...p}
                min={0}
                value={d[f]}
                onChange={(next) => set({ ...d, [f]: next })}
              />
            ) : (
              <NumberField
                {...p}
                variant="integer"
                useGrouping={f !== "model_year" && f !== "sort_weight"}
                min={f === "model_year" ? 1980 : f === "capacity_milli" ? 1 : f === "usage_hours" ? 0 : -2147483648}
                max={f === "model_year" ? 2100 : f === "usage_hours" || f === "sort_weight" ? 2147483647 : undefined}
                step={1}
                value={d[f]}
                onChange={(next) => set({ ...d, [f]: next })}
              />
            )
          }
        </Field>
      ))}
      {optionalText.map((f) => (
        <Field key={f} label={t(`sales.field.${f}`)} required={false}>
          {(p) =>
            f === "description" ? (
              <TextArea
                {...p}
                maxLength={maximum[f]}
                value={d[f]}
                onChange={(e) => set({ ...d, [f]: e.target.value })}
              />
            ) : (
              <TextInput
                {...p}
                maxLength={maximum[f]}
                value={d[f]}
                onChange={(e) => set({ ...d, [f]: e.target.value })}
              />
            )
          }
        </Field>
      ))}
    </Composer>
  );
}
