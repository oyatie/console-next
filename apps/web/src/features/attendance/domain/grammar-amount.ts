// SPDX-License-Identifier: LicenseRef-Proprietary
// A length of time as people type it. The server's half is `amount` in attendance domain records/grammar_hours.rs.
import entryWords from "../../../../../../backend/crates/attendance/domain/data/entry-words.json" with { type: "json" };

const WORDS = entryWords.words;
export const trimSpaces = (x: string) => x.replace(/^ +| +$/g, "");

const HOUR_UNITS = [...WORDS.hours, "h", "H"];
/**
 * `8` · `8.5` · `8:30` · `8h` · `8.5h` · `8h30m` · `90m`, or with the hours and minutes words → minutes. A unit-less fraction
 * below one hour (`0.5`) is an Excel time, not hours. A fraction must make whole minutes, counted in integers.
 */
export function amount(raw: string): number | null {
  const s = trimSpaces(raw);
  const whole = (h: string, m: number) => {
    const t = h.replace(/ +$/, "");
    return /^\d{1,2}$/.test(t) && m < 60 ? Number(t) * 60 + m : null;
  };
  const decimal = (n: string) => {
    const i = n.indexOf(".");
    if (i < 0) return null;
    const f = n.slice(i + 1);
    if (!/^\d{1,2}$/.test(f)) return null;
    const scale = f.length === 2 ? 100 : 10;
    const share = Number(f) * 60;
    const h = whole(n.slice(0, i), 0);
    return share % scale === 0 && h !== null ? h + share / scale : null;
  };
  const minuteUnit = [...WORDS.minutes, "m", "M"].find((u) => s.endsWith(u));
  if (minuteUnit) {
    const n = s.slice(0, -minuteUnit.length).replace(/ +$/, "");
    const hourUnit = HOUR_UNITS.find((u) => n.includes(u));
    if (!hourUnit) return /^\d{1,3}$/.test(n) ? Number(n) : null;
    const i = n.indexOf(hourUnit);
    const m = n.slice(i + hourUnit.length).replace(/^ +/, "");
    return /^\d{1,2}$/.test(m) ? whole(n.slice(0, i), Number(m)) : null;
  }
  const hourUnit = HOUR_UNITS.find((u) => s.endsWith(u));
  if (hourUnit) {
    const h = s.slice(0, -hourUnit.length).replace(/ +$/, "");
    return h.includes(".") ? decimal(h) : whole(h, 0);
  }
  const at = s.search(/[:.]/);
  if (at < 0) return whole(s, 0);
  const [h, m] = [s.slice(0, at), s.slice(at + 1)];
  if (s.includes(":")) return /^\d{2}$/.test(m) ? whole(h, Number(m)) : null;
  // A unit-less fraction of an hour below one (`0.375`) is an Excel time.
  return h === "" || h === "0" ? null : decimal(s);
}
