// SPDX-License-Identifier: LicenseRef-Proprietary
// The roles the dev bootstrap creates. A role created in any other form (indented, lowercase, inside a DO block) fails here, so it cannot slip past the reset.
export function bootstrapRoles(sql) {
  const roles = [...sql.matchAll(/^CREATE ROLE (\w+)/gm)].map((m) => m[1]);
  const created = sql.match(/\bCREATE\s+(ROLE|USER)\b/gi)?.length ?? 0;
  if (!roles.length || roles.length !== created) throw new Error(`the service bootstrap creates ${created} role(s) but ${roles.length} start a line with CREATE ROLE <name>; write each role that way so the reset drops it`);
  return roles;
}
