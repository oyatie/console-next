// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import type { AccessCatalog, AccessRole } from "../api";
import { ready, type DraftLine } from "../domain/grants";
import { idleAt, namesPeople } from "../domain/grid";
import { appointmentAlone, exitOpens, linesText, managingOpens, recordsOpen } from "../present";

/** What the chosen roles bring besides their lines, and what they do not do at the chosen scopes, before they are given. */
export function GrantReach({ lines, roles, cat }: { lines: readonly DraftLine[]; roles: readonly AccessRole[]; cat: AccessCatalog }) {
  const chosen = lines.filter(ready).map((l) => ({ l, role: roles.find((r) => r.id === l.role_id) }));
  const said = chosen.flatMap(({ l, role }) => {
    const exit = role?.lines.find((x) => x.domain === "exit");
    const records = role?.lines.some((x) => x.domain === "hr_basic" && x.levels.includes("edit")) && !exit?.levels.includes("edit");
    const manages = role?.lines.some((x) => x.domain === "access" && x.levels.includes("edit"));
    const rest = role ? idleAt(role.lines, cat.domains, l.scope.kind) : [];
    return [
      ...(role && namesPeople(role.lines) ? [t("accessGrants.names", { role: role.name_ko })] : []),
      ...(records ? [t("accessGrants.records", { role: role!.name_ko, opens: recordsOpen() })] : []),
      ...(manages ? [t("accessGrants.manage", { role: role!.name_ko, opens: managingOpens(l.scope.kind) })] : []),
      ...(exit ? [t("accessGrants.exit", { role: role!.name_ko, opens: exitOpens(exit.levels, l.scope.kind) })] : []),
      ...(rest.length ? [t("accessGrants.reach.idle", { role: role!.name_ko, lines: linesText(rest as AccessRole["lines"]) })] : []),
    ];
  });
  if (appointmentAlone(chosen.flatMap(({ role }) => role?.lines ?? []))) said.push(t("accessGrants.appointment"));
  return [...new Set(said)].map((text) => <div key={text} className="muted">{text}</div>);
}
