import { useQuery } from "@tanstack/react-query";
import { Link, getRouteApi } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { EMPLOYEE_STATUS, labeled } from "../../../lib/labels";
import { queryView } from "../../../lib/react/query-view";
import { Chip } from "../../../ui/chip";
import { Crumbs } from "../../../ui/page-head/crumbs";
import { RecordPattern } from "../../../ui/patterns/record";
import { employeeRef } from "../api";
import { NumberCard } from "./number-card";
import { RrnCard } from "./rrn-card";

const route = getRouteApi("/app/people/$id/identifiers");

/**
 * One person's identifiers: the employee number (changed with an effective date and a reason, the old one kept as an
 * alias that still finds them, and its history) and the resident registration number, masked unless revealed with a
 * reason. Reached from the person page.
 */
export function IdentifiersPage() {
  const { id } = route.useParams();
  const person = useQuery(employeeRef(id));
  const view = queryView(person);
  const refused = view === "denied" || view === "not-found";
  const d = refused || person.isPlaceholderData ? undefined : person.data;
  const status = d ? labeled(EMPLOYEE_STATUS, d.employee.status ?? "UNKNOWN") : null;

  return (
    <RecordPattern
      q={person}
      back={{ to: "/people", label: t("peopleJump.keys.group.roster") }}
      head={{
        title: t("identifiers.title", { name: "" }).trim(),
        recordTitle: d && t("identifiers.title", { name: d.employee.name }),
        titleId: "identifiers-title",
        crumbs: d ? <Crumbs items={[<Link key="person" to="/people/$id" params={{ id }} search={{}}>{d.employee.name}</Link>]} /> : undefined,
        meta: d && status ? (
          <>
            <bdi className="code">{d.employee.employee_number ?? t("identifiers.number.none")}</bdi>
            <Chip tone={status.tone}>{status.label}</Chip>
          </>
        ) : undefined,
      }}
      sections={
        d ? (
          <>
            <NumberCard employee={d.employee} />
            <RrnCard employeeId={d.employee.id} employeeStatus={d.employee.status} who={[d.employee.name, d.employee.employee_number].filter(Boolean).join(" ")} />
          </>
        ) : null
      }
      statusSegments={
        d && status
          ? [
              { id: "person", tone: "strong" as const, content: `${d.employee.name} ${d.employee.employee_number ?? ""}`.trim() },
              { id: "status", content: status.label },
            ]
          : undefined
      }
    />
  );
}
