// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { assignmentsRef, checklistRef, entitiesRef } from "../../../reference/entity/api";
import { unitsQuery } from "../../../reference/org/api";
import { useCan } from "../../../reference/authz/ui/use-can";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { eventsQuery, factsQuery, jobTitlesQuery } from "../api";
import { employeeCorrectionsQuery, personalFactsQuery, recordsQuery, registerFactsQuery } from "../api/record";
import { employeeRosterFieldsQuery } from "../api/roster-fields";
import { entityName } from "../../../reference/entity/domain/names";
import { answeredPlace, departmentPath } from "../domain/place";

type Detail = components["schemas"]["EmployeeDetail"];

/**
 * Every read the personnel card shows beside the employee itself. Each lands on its own: a section whose read is still
 * pending keeps its geometry, and one the server refuses says so in place (never the whole card).
 */
export function useCard(d: Detail) {
  const e = d.employee;
  const can = useCan();
  const manage = can("employee_directory_manage", "all");
  const editable = manage && e.status !== "EXITED";
  // The route waits for this read on arrival; mounting the card uses that answer.
  const correctionsEnabled = useReleaseToggle("hr-corrections");
  const customFieldsEnabled = useReleaseToggle("hr-custom-fields");
  const events = useQuery({ ...eventsQuery(e.id), refetchOnMount: false });
  const corrections = useQuery({ ...employeeCorrectionsQuery(e.id), enabled: correctionsEnabled, retry: false });
  const rosterFields = useQuery({ ...employeeRosterFieldsQuery(e.id), enabled: customFieldsEnabled, retry: false });
  const personal = useQuery({ ...personalFactsQuery(e.id), enabled: manage, retry: false });
  const register = useQuery({ ...registerFactsQuery(e.id), enabled: manage, retry: false });
  const facts = useQuery({ ...factsQuery(e.id), enabled: manage, retry: false });
  const records = useQuery({ ...recordsQuery(e.id), enabled: manage, retry: false });
  const titles = useQuery({ ...jobTitlesQuery, enabled: manage }).data?.items ?? [];
  // The earliest reservation (a dated act not applied yet): the head's next-scheduled line and the tag on the field it changes.
  const planned = (events.data?.items ?? []).filter((x) => x.state === "SCHEDULED").sort((a, b) => a.effective_date.localeCompare(b.effective_date))[0];
  const units = useQuery(unitsQuery).data?.items;
  const entities = useQuery(entitiesRef).data?.items ?? [];
  const phase = useQuery({ ...checklistRef, retry: false }).data?.phase;
  // Named by the person's own answers until the whole lists have answered (the card page reads the placements).
  const answered = answeredPlace(d, useQuery({ ...assignmentsRef(e.id), enabled: false }).data?.items);
  const entity = entities.find((x) => x.id === e.legal_entity_id);
  const workplace = entity?.workplaces.find((w) => w.id === e.workplace_id);
  // The department path below the workplace (production dept › production1team); the workplace itself is named on its own.
  const path = units ? departmentPath(units, e.org_unit_id) : answered.path ?? [];
  return {
    d,
    e,
    /** The version a form opens on: that of the oldest read its values come from, so none of them is older than it says. */
    at: [personal, register, facts].reduce((at, q) => (q.data && Date.parse(q.data.updated_at) < Date.parse(at) ? q.data.updated_at : at), e.updated_at),
    editable,
    readable: manage,
    manage,
    /** A reader who cannot change the record asks HR instead (BW-17). */
    request: !manage && can("employee_directory_read"),
    /** Who links accounts (the access tab). */
    users: can("user_manage"),
    events,
    corrections,
    rosterFields,
    personal,
    register,
    facts,
    records,
    /** The person's facts have answered once: the sections draw then, in their final shape. Drawn before, a field read
     * "missing" and then grew by its value under the reader. A later refetch never hides them. */
    settled: [personal, register, facts].every((q) => q.isFetched),
    planned,
    /** A grade, position, duty title, job or job family id as the tenant's list names it. */
    title: (id: string | null | undefined) => titles.find((x) => x.id === id)?.label,
    setup: phase === "SETUP",
    place: { entity: entityName(entity ?? { current: answered.entity }) || e.company, workplace: workplace?.current?.name ?? answered.workplace ?? null, path },
  };
}
export type Card = ReturnType<typeof useCard>;
