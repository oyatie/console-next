// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { announce } from "../../../lib/react/announce";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { readGroup } from "../../../lib/react/query-view";
import { checklistRef, entitiesRef, orgStructureRef } from "../../../reference/entity/api";
import { unitsQuery } from "../../../reference/org/api";
import { Banner } from "../../../ui/banner/banner";
import { Button, Form } from "../../../ui/button/button";
import { commitLabel } from "../../../ui/composer/actions";
import { isDate } from "../../../ui/date/days";
import { PathPicker } from "../../../ui/path-picker/path-picker";
import { placeOptions } from "../domain/register-place";
import { placeRefusalText } from "../present";
import { PlacePath } from "./place-path";
import { placeText } from "./register-text";
import { UnplacedWhen } from "./unplaced-when";
import type { Card } from "./use-card";
import { usePlacePeople, type Held } from "./use-place-people";
import s from "./data-health.module.css";

/** The unplaced screen's placement for one person: at once during setup, on the chosen date after go-live. */
export function PlaceForm({ c, department }: { c: Card; department: boolean }) {
  const units = useQuery(unitsQuery);
  const entities = useQuery(entitiesRef);
  const structure = useQuery({ ...orgStructureRef, retry: false });
  const checklist = useQuery({ ...checklistRef, retry: false });
  const [unitId, setUnitId] = useState("");
  const [date, setDate] = useState("");
  const [invalid, setInvalid] = useState(false);
  const [held, setHeld] = useState<Held | null>(null);
  const today = todayKst();
  const placer = usePlacePeople(() => announce(t("dataHealth.pane.saved", { field: t(department ? "dataHealth.field.department_missing" : "dataHealth.field.unplaced"), name: c.e.name })), setHeld);
  return (
    <QueryState q={readGroup([units, entities, structure, checklist])}>
      {() => {
        const setup = checklist.data?.phase === "SETUP";
        const all = units.data?.items ?? [];
        const options = placeOptions(all, structure.data?.entities ?? [], entities.data?.items ?? [], department ? "unit" : null)
          .filter((o) => !c.e.legal_entity_id || o.entityId === c.e.legal_entity_id);
        const to = options.find((o) => o.unit.id === unitId);
        const ready = to && (setup || (isDate(date) && !invalid));
        const refused = held?.refused[0];
        return (
          <Form
            className={s.form}
            aria-label={t("unplaced.target.findLabel")}
            noValidate
            onSubmit={() => ready ? placer.mutate({ people: [c.e], target: { unitId, entityId: to.entityId, workplaceId: to.workplaceId }, setup, effectiveDate: setup ? today : date }) : announce(t("empFix.cons.press"))}
          >
            <PathPicker
              options={options.map((o) => ({ id: o.unit.id, text: placeText(all, o), content: <PlacePath option={o} units={all} />, count: t("unplaced.target.count", { n: o.unit.headcount }) }))}
              value={unitId}
              onChange={(id) => (setUnitId(id), setHeld(null))}
              placeholder={t("unplaced.target.findAll")}
              label={t("unplaced.target.findLabel")}
              openLabel={t("unplaced.target.open")}
            />
            {!setup && <UnplacedWhen today={today} value={date} onChange={setDate} onInvalid={setInvalid} />}
            {refused && <Banner tone="warn" live="assertive" title={placeRefusalText(refused.code, held.setup)} />}
            <CommandError error={placer.error} />
            <div className={s.save}><Button type="submit" variant="primary" size="sm" aria-disabled={ready ? undefined : true} disabled={placer.isPending}>{commitLabel(setup ? { kind: "profile", mode: "save" } : { kind: "appointment", mode: "apply" })}</Button></div>
          </Form>
        );
      }}
    </QueryState>
  );
}
