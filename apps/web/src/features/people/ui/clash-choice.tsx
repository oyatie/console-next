// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Banner } from "../../../ui/banner/banner";
import { ChipChoice } from "../../../ui/choice/chip-choice";
import { changedBy } from "../present";
import type { Pick, useClash } from "./use-clash";

/** Who changed the record first and when, and for each field they changed the two values to choose from, none preselected. */
export function ClashChoice({ id, error, clash }: { id: string; error: unknown; clash: ReturnType<typeof useClash> }) {
  return (
    <div id={id} role="alert">
      <Banner tone="danger" title={changedBy(error)}>
        {clash.rows.map((x) => (
          <ChipChoice
            key={x.key}
            label={x.label}
            value={clash.picks[x.key] ?? null}
            onChange={(v) => clash.onPick(x.key, v as Pick)}
            options={[{ value: "mine", label: t("empCard.conflict.mine", { value: x.mine || "—" }) }, { value: "theirs", label: t("empCard.conflict.theirs", { value: x.now || "—" }) }]}
          />
        ))}
      </Banner>
    </div>
  );
}
