// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import type { AccessCatalog, AccessRole } from "../api";
import { ready, type DraftLine } from "../domain/grants";
import { idleAt, namesPeople } from "../domain/grid";
import { linesText } from "../present";

/** What the chosen roles bring besides their lines, and what they do not do at the chosen scopes, before they are given. */
export function GrantReach({ lines, roles, cat }: { lines: readonly DraftLine[]; roles: readonly AccessRole[]; cat: AccessCatalog }) {
  const said = lines.filter(ready).flatMap((l) => {
    const role = roles.find((r) => r.id === l.role_id);
    const rest = role ? idleAt(role.lines, cat.domains, l.scope.kind) : [];
    return [
      ...(role && namesPeople(role.lines) ? [t("accessGrants.names", { role: role.name_ko })] : []),
      ...(role?.lines.some((x) => x.domain === "exit") ? [t("accessGrants.settlement", { role: role.name_ko })] : []),
      ...(rest.length ? [t("accessGrants.reach.idle", { role: role!.name_ko, lines: linesText(rest as AccessRole["lines"]) })] : []),
    ];
  });
  return [...new Set(said)].map((text) => <div key={text} className="muted">{text}</div>);
}
