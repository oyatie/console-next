// SPDX-License-Identifier: LicenseRef-Proprietary
// An observer or React read boundary can still hold a previous page after its query is reset.
// Weak references to its returned objects let those boundaries discard it without storing row data.
const retired = new WeakSet<object>();
let generation = 0;
export const readAuthorityGeneration = () => generation;
export function advanceReadAuthority() { generation++; }
export function retireReadAnswer(value: unknown) {
  if (typeof value === "object" && value !== null) retired.add(value);
}
export const isRetiredRead = (value: unknown) => typeof value === "object" && value !== null && retired.has(value);
