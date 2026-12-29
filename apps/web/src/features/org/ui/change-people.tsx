// SPDX-License-Identifier: LicenseRef-Proprietary
import { Fragment } from "react";
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";

type Blocker = components["schemas"]["OrgChangePreflightBlocker"];

/** The people a check names, each opening their record; those it only counts follow as a number. */
export function ChangePeople({ people, count }: { people: NonNullable<Blocker["people"]>; count: number }) {
  const more = count - people.length;
  return (
    <>
      {people.map((p, i) => (
        <Fragment key={p.employeeId}>
          {i > 0 && " · "}
          <Link to="/people/$id" params={{ id: p.employeeId }} target="_blank" rel="noopener noreferrer">{p.name}</Link>
          {p.employeeNumber && <> <bdi className="num">{p.employeeNumber}</bdi></>}
        </Fragment>
      ))}
      {more > 0 && <> · {t("orgChange.preflight.people.more", { count: more })}</>}
    </>
  );
}
