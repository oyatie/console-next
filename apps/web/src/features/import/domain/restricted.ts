// SPDX-License-Identifier: LicenseRef-Proprietary
// Mirrors backend `classification.rs` and `pii.rs` restricted-header rules so column mapping filters disallowed targets client-side.
import rules from "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };

type RestrictedKind = "rrn" | "phone" | "unmapped" | (string & {});

function normalizeHeaderLabel(raw: string): string {
  return raw.replace(/\s+/g, "");
}

function importHeaderMatchKey(header: string): string {
  return normalizeHeaderLabel(header)
    .replace(/[()[\]{}_\-/\\.·:]/g, "")
    .toLowerCase();
}

const rrnKeys = new Set(rules.rrnAliases.map(importHeaderMatchKey));
const phoneKeys = new Set(rules.phoneAliases.map(importHeaderMatchKey));
const addressKeys = new Set(rules.addressAliases.map(importHeaderMatchKey));
const contactKeys = new Map(Object.entries(rules.emergencyContactAliases).flatMap(([target, headers]) => [target, ...headers].map((h) => [importHeaderMatchKey(h), target] as const)));
// Our own form's restricted columns (identity number, mobile phone, home address, personal email, note), with or
// without the required mark, each kept to its own target (backend `form_target_for_header`); a test keeps them equal to the form.
const formKeys = new Map(Object.entries(rules.formLabels).flatMap(([target, labels]) => [target, ...labels].map((l) => [importHeaderMatchKey(l), target] as const)));
const dobKeys = new Set(rules.canonicalDobAliases.map(importHeaderMatchKey));
// A field's own label that holds a restricted word (a home address, the severance interim-settlement date) is that
// field's header: never dropped, and mapped to that field only.
const ownLabelTargets = new Map(Object.entries(rules.fieldLabels).map(([target, label]) => [importHeaderMatchKey(label), target]));
const ownLabelKeys = new Set(ownLabelTargets.keys());
const worksiteAddressKeys = new Set(rules.locationWorksiteAddressAliases.map(importHeaderMatchKey));

export function isPii2RestrictedHeader(header: string): boolean {
  const lower = header.toLowerCase();
  const matchKey = importHeaderMatchKey(header);
  const hasWorkQualifier =
    rules.workQualifiersKo.some((q) => matchKey.includes(q)) ||
    rules.workQualifiersEn.some((q) => matchKey.includes(q));
  const restrictedAddr =
    matchKey === rules.pii2AddrFragmentKo ||
    ((header.includes(rules.pii2AddrFragmentKo) || matchKey.includes(rules.pii2AddrFragmentKo)) && !hasWorkQualifier);
  return (
    restrictedAddr ||
    header.includes(rules.pii2DobFragmentKo) ||
    matchKey.includes(rules.pii2DobFragmentKo) ||
    rules.restrictedFragmentsEn.some((fragment) => lower.includes(fragment) || matchKey.includes(fragment))
  );
}

function isRestrictedEmployeeImportHeader(header: string): boolean {
  const matchKey = importHeaderMatchKey(header);
  return (
    rules.restrictedFragmentsKo.some((fragment) => header.includes(fragment) || matchKey.includes(fragment)) ||
    isPii2RestrictedHeader(header)
  );
}

export function allowedRestrictedTarget(header: string): string | null {
  const key = importHeaderMatchKey(header);
  if (key === "rrn" || rrnKeys.has(key)) return "rrn";
  if (key === "phone" || phoneKeys.has(key)) return "phone";
  if (addressKeys.has(key)) return "address";
  if (contactKeys.has(key)) return contactKeys.get(key)!;
  return formKeys.get(key.replace(/\*+$/, "")) ?? null;
}

export function isDroppedEmployeeImportHeader(header: string): boolean {
  const key = importHeaderMatchKey(header);
  if (allowedRestrictedTarget(header) !== null) return true;
  if (dobKeys.has(key) || worksiteAddressKeys.has(key) || ownLabelKeys.has(key.replace(/\*+$/, ""))) return false;
  return isRestrictedEmployeeImportHeader(header);
}

export function restrictedKind(header: string): RestrictedKind | null {
  if (!isDroppedEmployeeImportHeader(header)) {
    const own = ownLabelTargets.get(importHeaderMatchKey(header).replace(/\*+$/, ""));
    return own && isRestrictedEmployeeImportHeader(header) ? own : null;
  }
  return allowedRestrictedTarget(header) ?? "unmapped";
}

export function isAllowedTargetForHeader(header: string, target: string | null): boolean {
  if (target == null || target === "") return true;
  const kind = restrictedKind(header);
  if (kind === null) return true;
  if (kind === "unmapped") return false;
  return target === kind;
}

export function allowedTargetsForHeader(header: string, availableTargets: readonly string[], currentTarget?: string | null): string[] {
  const kind = restrictedKind(header);
  if (kind === null) return [...availableTargets];
  if (kind === "unmapped") return [];
  if (availableTargets.includes(kind) || currentTarget === kind) return [kind];
  return [];
}
