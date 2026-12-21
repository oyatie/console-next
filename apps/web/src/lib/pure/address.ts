// A hand-typed Korean address read into the structured fields the server requires for an unverified (manual) row:
// the province is the first word, the district the next one or two words ending in si, gun or gu. Pure.

import rules from "../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };

// Ends in si (city), gun (county) or gu (district).
const DISTRICT_END = /[\uC2DC\uAD70\uAD6C]$/;
// The same, romanized (Gangnam-gu).
const ROMANIZED_END = /-(?:si|gun|gu)$/i;
// Sejong has no city, county or district: its province stands for its district too.
const SEJONG = new Set(rules.sejongProvinces.map((name) => name.toLowerCase()));

/** The manual address for a typed line, or null when it names no district (the server refuses one without). */
export function manualAddress(text: string) {
  const road = text.trim().replace(/\s+/g, " ");
  const [si = "", ...rest] = road.split(" ");
  const sgg: string[] = [];
  for (const w of rest) if (sgg.length < 2 && (DISTRICT_END.test(w) || ROMANIZED_END.test(w))) sgg.push(w); else break;
  if (!sgg.length && SEJONG.has(si.toLowerCase())) sgg.push(si);
  return sgg.length ? { source: "MANUAL_UNVERIFIED" as const, road_addr_part1: road, si_nm: si, sgg_nm: sgg.join(" ") } : null;
}
