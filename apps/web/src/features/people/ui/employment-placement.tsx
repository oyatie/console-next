import { QueryState } from "../../../lib/react/query-state";
import { readGroup } from "../../../lib/react/query-view";
import { EntityName } from "../../../reference/entity/ui/entity-name";
import { useQuery } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { assignmentsRef, entitiesRef } from "../../../reference/entity/api";
import { buttonClass } from "../../../ui/button/button-class";
import { entityName } from "../../../reference/entity/domain/names";

type Placement = components["schemas"]["EmploymentAssignment"];

/**
 * The employer of record and place of work (design §3.9), from the effective-dated assignments by id, not from
 * the text copied at registration. Earlier placements (a move between workplaces or entities) are listed under
 * the current one. Renders `dt`/`dd` pairs for the profile's list.
 */
export function EmploymentPlacement({ employeeId, className }: { employeeId: string; className?: string }) {
  const q = useQuery(assignmentsRef(employeeId));
  const list = useQuery(entitiesRef);
  const entities = list.data?.items ?? [];
  const items = q.data?.items ?? [];
  // The placements name their own entity and workplace; the whole list is waited for only where a name is missing.
  const named = (a: Placement) => entities.find((e) => e.id === a.legal_entity_id) ?? { current: a.legal_entity_names };
  const workplaceName = (a: Placement) => entities.flatMap((e) => e.workplaces).find((w) => w.id === a.workplace_id)?.current?.name ?? a.workplace_name ?? "—";
  const unnamed = items.some((a) => (a.legal_entity_id && !a.legal_entity_names) || (a.workplace_id && !a.workplace_name));
  const now = items.find((a) => !a.valid_to) ?? items[0];
  const before = items.filter((a) => a !== now);
  return (
    <QueryState q={readGroup(unnamed ? [q, list] : [q])}>{() => <dl className={className}>
      <dt>{t("people.field.legalEntity")}</dt>
      <dd>
        {now?.legal_entity_id ? <Link className={buttonClass("ghost")} to="/org/entities/$id" params={{ id: now.legal_entity_id }}><EntityName entity={named(now)} /></Link> : now ? t("people.field.entityUnmapped") : "—"}
      </dd>
      <dt>{t("people.field.workplace")}</dt>
      <dd>
        {now?.workplace_id && now.legal_entity_id ? (
          <Link className={buttonClass("ghost")} to="/org/entities/$id" params={{ id: now.legal_entity_id }} search={{ wp: now.workplace_id }}>{workplaceName(now)}</Link>
        ) : (
          now ? workplaceName(now) : "—"
        )}
        {now && <span className="muted num"> · {t("people.field.since", { date: fmtDate(now.valid_from) })}</span>}
        {before.length > 0 && (
          <ul className="list-plain muted">
            {before.map((a) => (
              <li key={a.valid_from} className="num">{t("people.field.placedBefore", { entity: entityName(named(a)) || "—", workplace: workplaceName(a), from: fmtDate(a.valid_from), to: a.valid_to ? fmtDate(a.valid_to) : "" })}</li>
            ))}
          </ul>
        )}
      </dd>
    </dl>}</QueryState>
  );
}
