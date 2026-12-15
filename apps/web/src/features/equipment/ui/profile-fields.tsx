// SPDX-License-Identifier: LicenseRef-Proprietary
import { valueOf } from "../domain/fields";
import { t } from "@console/i18n";
import type { Asset, AssetPatch, NewAsset } from "../api/registry";
import type { InputField, Values } from "../domain/fields";
import { options } from "../present";
import { LocalRefusal } from "../../../lib/refusal";

const statuses = ["rented", "spare", "disposed", "replacement", "sold"] as const;
const editable = [
  "customer_name",
  "site_name",
  "specification",
  "ton_text",
  "management_no",
  "model",
  "maker",
  "vin",
] as const;
export function profileFields(create: boolean): InputField[] {
  return [
    ...(create ? [{ key: "equipment_no" }] : []),
    { key: "status", kind: "select", options: options(statuses) },
    ...editable.map((key, i) => ({ key, optional: i > 3 })),
  ];
}
export function profileValues(row: Asset): Values {
  return Object.fromEntries([["status", row.status], ...editable.map((k) => [k, row[k] ?? ""])]);
}
const status = (v: string) => {
  const s = statuses.find((x) => x === v);
  if (!s) throw new LocalRefusal(t("equipment.invalid"));
  return s;
};
export function createInput(v: Values): NewAsset {
  return {
    equipment_no: valueOf(v, "equipment_no"),
    status: status(valueOf(v, "status")),
    customer_name: valueOf(v, "customer_name"),
    site_name: valueOf(v, "site_name"),
    specification: valueOf(v, "specification"),
    ton_text: valueOf(v, "ton_text"),
    management_no: v.management_no?.trim() || undefined,
    model: v.model?.trim() || undefined,
    maker: v.maker?.trim() || undefined,
    vin: v.vin?.trim() || undefined,
  };
}
export function editInput(row: Asset, v: Values): AssetPatch {
  const changed: AssetPatch = {};
  for (const key of editable) {
    const value = v[key]?.trim() || "";
    if (value !== (row[key] ?? "")) Object.assign(changed, { [key]: value || null });
  }
  if (valueOf(v, "status") !== row.status) changed.status = status(valueOf(v, "status"));
  return changed;
}
