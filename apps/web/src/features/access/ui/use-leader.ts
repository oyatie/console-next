// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { LEADER, leaderRoleId, personQuery, type AccessRole } from "../api";
import { NO_END, type DraftLine } from "../domain/grants";
import { find, nodeScope, offered, type KindRule, type OrgNode } from "../domain/scope";

/**
 * The team leader's role, ready to grant in a company that has none by that name: it is added with the first grant. Picking
 * it offers the person's own team and no end date, both changeable on the line.
 */
export function useLeader({ roles, employeeId, roots, rules }: {
  roles: readonly AccessRole[];
  employeeId: string | null | undefined;
  roots: readonly OrgNode[];
  rules: readonly KindRule[];
}) {
  const unit = useQuery({ ...personQuery(employeeId ?? ""), enabled: !!employeeId }).data?.employee.org_unit_id;
  const name = t("access.role.leader");
  const choices = roles.some((r) => r.name_ko === name) ? roles : [...roles, { ...LEADER, name_ko: name }];
  const team = unit ? find(offered(roots, rules), unit)?.node : undefined;
  return {
    choices,
    /** A changed line; one that just became the leader's gets the team and the open end it still lacks. */
    fill: (was: DraftLine, next: DraftLine): DraftLine =>
      next.role_id === was.role_id || choices.find((r) => r.id === next.role_id)?.name_ko !== name
        ? next
        : { ...next, scope: next.scope ?? (team ? nodeScope(team) : null), end: next.end ?? NO_END },
    /** Operations or invite lines with the ready-made role added and named by its id. */
    settle: async <L extends object>(lines: L[]): Promise<L[]> => {
      const ready = (l: L) => "role_id" in l && l.role_id === LEADER.id;
      if (!lines.some(ready)) return lines;
      const role_id = await leaderRoleId(name);
      return lines.map((l) => (ready(l) ? { ...l, role_id } : l));
    },
  };
}
