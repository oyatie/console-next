// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { personName } from "../../../reference/person/present";
import css from "../../../reference/org/ui/structure.module.css";
import { ToggleButton } from "../../../ui/button/button";
import { Muted } from "../../../ui/muted/muted";
import type { GrantChoice } from "../domain/dissolve-plan";

/** One person's access on a closing department; `open` while its reader may decide on it, `to` where it can move, `ended` once the department is closed. */
export type AccessRow = { id: string; name?: string | null; role: string; unit?: string; state?: string; open: boolean; ended?: boolean; to?: string };

/** Access on a closing department: moved to where its people go, or ended. Only what somebody proposed is pressed beforehand: access is never moved silently. */
export function AccessChoices({ rows, choices, onChoose }: { rows: readonly AccessRow[]; choices: ReadonlyMap<string, GrantChoice>; onChoose: (id: string, c: GrantChoice) => void }) {
  return (
    <ul className={`${css.list} ${css.roomy}`}>
      {rows.map((r) => {
        const who = [personName(r.name, t("orgUnit.dissolve.grantAccount")), r.role, r.unit].filter(Boolean).join(" · ");
        const choice = (c: GrantChoice, label: string) => <ToggleButton look="chip" size="sm" pressed={choices.get(r.id) === c} onClick={() => onChoose(r.id, c)}>{label}</ToggleButton>;
        return (
          <li key={r.id}>
            <b>{who}</b>
            {r.state && <Muted>{r.state}</Muted>}
            {r.open && (
              <div role="group" aria-label={who} className={`row ${css.right}`}>
                {r.to && choice("rescope", t("orgUnit.dissolve.grantRescope", { to: r.to }))}
                {choice("end", t(r.ended ? "orgChangeAccess.leave" : "orgUnit.dissolve.grantEnd"))}
              </div>
            )}
          </li>
        );
      })}
    </ul>
  );
}
