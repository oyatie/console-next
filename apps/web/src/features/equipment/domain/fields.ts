// SPDX-License-Identifier: LicenseRef-Proprietary
export type Values = Record<string, string>;
export type InputField = {
  key: string;
  kind?: "number" | "select" | "datetime-local" | "date" | "text";
  optional?: boolean;
  min?: number;
  max?: number;
  length?: number;
  options?: readonly { value: string; label: string }[];
};
export function fieldError(fields: readonly InputField[], values: Values) {
  return fields.some((f) => {
    const v = values[f.key]?.trim() || "";
    if (!v) return !f.optional;
    if (f.kind === "number")
      return (
        !Number.isSafeInteger(Number(v)) || Number(v) < (f.min ?? 0) || Number(v) > (f.max ?? Number.MAX_SAFE_INTEGER)
      );
    if (f.kind === "select") return !f.options?.some((o) => o.value === v);
    if (f.kind === "datetime-local") return !Number.isFinite(new Date(v + "+09:00").getTime());
    return f.length !== undefined && v.length > f.length;
  });
}
export const kstInstant = (v: string) => new Date(v + "+09:00").toISOString();

/** Commands consume only values required and validated by their displayed fields. */
export const valueOf = (values: Values, key: string) => values[key]?.trim() ?? "";
