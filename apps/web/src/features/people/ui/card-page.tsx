// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { useFreshOnArrival } from "../../../lib/react/arrival";
import { freshOnOpen } from "../../../lib/query";
import { contractsQuery, employeeQuery, endOptionsQuery, eventsQuery, exitCasesQuery, factsQuery, jobTitlesQuery, personBindingReviewsQuery } from "../api";
import { bankAccountQuery, employeeCorrectionsQuery, personalFactsQuery, recordsQuery, registerFactsQuery, rrnStatusQuery } from "../api/record";
import { answeredPlace } from "../domain/place";
import { useReleaseToggle, useReleaseTogglesReady } from "../../../lib/release-toggles";
import { assignmentsRef, entitiesRef } from "../../../reference/entity/api";
import { unitsQuery } from "../../../reference/org/api";
import { queryView } from "../../../lib/react/query-view";
import { authzApplies, authzQuery, granted, myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { peopleNamesAccess } from "../../../reference/authz/domain/people-names";
import { useBankReadable } from "./use-bank-readable";
import { directorySearch } from "./use-linked-account";
import { CardConsole } from "./card-console";
import { PersonWork } from "./person-work";

const route = getRouteApi("/app/people/$id");

/** The person's page: their card, or for a holder of an exit or salary account line alone the work of that line. */
export function EmployeeCard() {
  const { id } = route.useParams();
  const access = useQuery(myAccessQuery).data;
  const named = Boolean(access && accessRefusal(access, peopleNamesAccess) === null);
  if (access && named && accessRefusal(access, operationAccess["GET /api/v1/employees"]) !== null) return <PersonWork id={id} refused={<PersonnelCard named={false} />} />;
  return <PersonnelCard named={named} />;
}

/** The personnel card (E2): loading keeps the final geometry, a person outside the reader's grant reads as not found. */
function PersonnelCard({ named }: { named: boolean }) {
  const { id } = route.useParams();
  const [opened, setOpened] = useState<string | null>(null);
  const record = employeeQuery(id), placement = assignmentsRef(id);
  const detail = useFreshOnArrival(useQuery(record), record);
  // The card's layout depends on the reader's grant (a manager's head carries verbs and field marks): hold the skeleton
  // until /me/authz has answered, so a cold load never draws a reader's head and then grows it under the pointer.
  const authz = useQuery({ ...authzQuery, enabled: authzApplies() });
  // So are the dated facts the record's rows are drawn with (its action history: a field's "since … · promotion" line; its
  // placement history), read alongside the person: a row never grows a line under the pointer when they land.
  const events = freshOnOpen(useQuery({ ...eventsQuery(id), refetchOnMount: "always" }));
  // Field corrections share the spine with those acts (hr-corrections): one landing later pushed its foot down. Whether
  // they are read at all waits on the toggle list, so the card waits for that too.
  const togglesReady = useReleaseTogglesReady();
  const correctionsEnabled = useReleaseToggle("hr-corrections");
  const corrections = freshOnOpen(useQuery({ ...employeeCorrectionsQuery(id), enabled: correctionsEnabled, retry: false, refetchOnMount: "always" }));
  const placed = useFreshOnArrival(useQuery(placement), placement);
  // Only until each first answers: a read the reader may not make (403) retries behind the card, never behind the skeleton.
  const first = (q: { isPending: boolean; failureCount: number }) => q.isPending && q.failureCount === 0;
  // The person's own two answers name their place; a whole list is read before the record is drawn only where both are in
  // and a name is missing.
  const { needs } = detail.data && !first(placed) ? answeredPlace(detail.data, placed.data?.items) : { needs: { entities: false, units: false } };
  const entities = useFreshOnArrival(useQuery({ ...entitiesRef, enabled: needs.entities }), entitiesRef);
  const units = useQuery({ ...unitsQuery, enabled: needs.units });
  const can = granted(authz.data?.capabilities, authz.isError);
  const manage = can("employee_directory_manage", "all");
  const users = can("user_manage");
  // Contracts and end-options change the height of sections and the action row: read them before exposing controls.
  const rrn = freshOnOpen(useQuery({ ...rrnStatusQuery(id), enabled: manage, retry: false, refetchOnMount: "always" }));
  // The salary account row answers on its own grant, asked for only by a reader holding it; it settles before the sections draw.
  const bankRead = useBankReadable();
  const bank = freshOnOpen(useQuery({ ...bankAccountQuery(id), enabled: bankRead.readable, retry: false, refetchOnMount: "always" }));
  const contracts = freshOnOpen(useQuery({ ...contractsQuery(id), enabled: manage, refetchOnMount: "always" }));
  const ends = freshOnOpen(useQuery({ ...endOptionsQuery(id), enabled: manage, refetchOnMount: "always" }));
  // The key becomes known after the employee read; a cached key must fetch even when this observer was already mounted.
  // It adds the invite button alone, whose place the head holds: the record does not wait for it.
  useQuery({ ...directorySearch(detail.data?.employee.employee_number || detail.data?.employee.name || "", true), enabled: users && !!detail.data, staleTime: 0, refetchOnMount: "always" });
  // The exit block's first answer changes section 4's height, so it settles before the controls appear too.
  const exits = freshOnOpen(useQuery({ ...exitCasesQuery({ employeeId: id }), refetchOnMount: "always" }));
  // Open binding evidence adds the identity review chip and button to the name row (wrapping it): it lands with the head.
  const binding = useQuery({ ...personBindingReviewsQuery(id), enabled: manage });
  // The sections draw once the person's facts answer (useCard): asked for only after the record mounted, they were one
  // more wait after this one, and the sections' verbs came seconds late on a slow server.
  const personal = useQuery({ ...personalFactsQuery(id), enabled: manage, retry: false });
  const register = useQuery({ ...registerFactsQuery(id), enabled: manage, retry: false });
  const facts = useQuery({ ...factsQuery(id), enabled: manage, retry: false });
  // Asked for together with the rest, and not waited for: the history counts and names its entries from these two. The
  // filings and the whole lists fill places the drawn record holds for them, and its sections ask for them then: beside
  // the reads above they only take the server's time from the first view.
  useQuery({ ...recordsQuery(id), enabled: manage, retry: false });
  useQuery({ ...jobTitlesQuery, enabled: manage });
  const loading = (authzApplies() && authz.isPending) || !togglesReady || first(events) || (correctionsEnabled && first(corrections)) || first(placed) || (needs.entities && first(entities)) || (needs.units && first(units)) || first(bankRead.access) || (bankRead.readable && first(bank)) || (manage && (first(contracts) || first(ends) || first(exits) || first(rrn) || first(binding) || first(personal) || first(register) || first(facts)));
  if (detail.isSuccess && !loading && opened !== id) setOpened(id);

  const card = <CardConsole id={id} detail={detail} loading={loading} opened={opened} />;
  const view = queryView(detail);
  // Outside the directory's scope, yet perhaps at the scope of a line that names the person.
  return named && (view === "denied" || view === "not-found") ? <PersonWork id={id} refused={card} /> : card;
}
