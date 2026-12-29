// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { QueryState } from "../../../lib/react/query-state";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { Card } from "../../../ui/card/card";
import { Muted } from "../../../ui/muted/muted";
import { Page } from "../../../ui/page/page";
import { personNameQuery } from "../api";
import { namePlace } from "../present";
import { BankAccountField } from "./bank-account-field";
import { CardTrail } from "./card-console-loaded";
import { ExitCases } from "./exit-block";
import { useBankReadable } from "./use-bank-readable";

const route = getRouteApi("/app/people/$id");

/**
 * One person for a holder of an exit or a salary account line who does not read the record: the name, the number, the
 * place, and the work of those lines. `refused` is shown when the lines do not reach this person either.
 */
export function PersonWork({ id, refused }: { id: string; refused: ReactNode }) {
  const { act } = route.useSearch();
  const q = useQuery(personNameQuery(id));
  const access = useQuery(myAccessQuery).data;
  const bank = useBankReadable();
  const person = q.data?.items[0];
  if (!person) return q.isPending ? <QueryState q={q} layout="record">{() => null}</QueryState> : refused;
  const exits = access && accessRefusal(access, { domain: "exit", level: "view" }) === null;
  return (
    <Page floorplan="P-02" head={{ title: person.name, titleId: "person", crumbs: <CardTrail />, meta: <>{person.employee_number && <bdi className="code">{person.employee_number}</bdi>} {namePlace(person)}</> }}>
      {exits && <ExitCases employee={{ id: person.id, name: person.name, employee_number: person.employee_number ?? undefined, org_unit: person.org_unit ?? undefined }} act={act} />}
      {bank.readable && (
        <Card label={t("identifiers.bank.field")}>
          <BankAccountField employeeId={person.id} who={person.name} />
        </Card>
      )}
      {!exits && !bank.readable && <Muted>{t("people.names.appointment")}</Muted>}
    </Page>
  );
}
