// A hand-typed Korean address read into the structured fields the server requires for an unverified (manual) row:
// the province is the first word, the district the next one or two words ending in si, gun or gu. Pure.

import rules from "../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };

// Ends in si (city), gun (county) or gu (district).
const DISTRICT_END = /[\uC2DC\uAD70\uAD6C]$/;
// The same, romanized (Gangnam-gu).
const ROMANIZED_END = /-(?:si|gun|gu)$/i;
// Sejong has no city, county or district: its province stands for its district too.
const SEJONG = new Set(rules.sejongProvinces.map((name) => name.toLowerCase()));

/**
 * The province and district a typed line (or an administrative-district label) names, in Hangul or romanized;
 * `sgg_nm` null when it names no district, which the server refuses for a manual address.
 */
export function district(text: string): { si_nm: string; sgg_nm: string | null } {
  const [si = "", ...rest] = text.trim().split(/\s+/);
  const sgg: string[] = [];
  for (const w of rest) if (sgg.length < 2 && (DISTRICT_END.test(w) || ROMANIZED_END.test(w))) sgg.push(w); else break;
  if (!sgg.length && SEJONG.has(si.toLowerCase())) sgg.push(si);
  return { si_nm: si, sgg_nm: sgg.join(" ") || null };
}

/** The manual address for a typed line, or null when it names no district (the server refuses one without). */
export function manualAddress(text: string) {
  const road = text.trim().replace(/\s+/g, " ");
  const { si_nm, sgg_nm } = district(road);
  return sgg_nm ? { source: "MANUAL_UNVERIFIED" as const, road_addr_part1: road, si_nm, sgg_nm } : null;
}
