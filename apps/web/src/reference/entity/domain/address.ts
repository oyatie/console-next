// A Korean address as the address field holds it, and as the server stores it. Shared by every slice that asks
// for a workplace's address. Pure.
import type { CodeRef, KrAddress } from "@console/api/pending";
import { district } from "../../../lib/pure/address";

/**
 * An address as the address field holds it. `verified` false: typed by hand while search was down. `juso`: the
 * search result it came from, with its codes, so the server stores the structured address and not the text.
 * `district`: picked from the administrative-district list when the typed line names none.
 */
export type AddrDraft = { key?: string; road: string; jibun?: string; zip: string; detail: string; verified: boolean; juso?: KrAddress; district?: CodeRef | null };

/**
 * The structured address: the search result with its codes, or, typed by hand while search was down, the text
 * marked unverified. Nothing is read from the certificate, so `as_printed` stays empty. A hand-typed address takes
 * its province and district from its words (Hangul or romanized), unless the user picked its district from the
 * administrative-district list (then the code and names come from the list).
 */
export const krAddress = (a: AddrDraft): KrAddress => ({
  ...(a.juso ?? { source: "MANUAL_UNVERIFIED" as const, road_addr_part1: a.road.trim(), zip_no: a.zip || null, ...(a.district ? picked(a.district) : district(a.road)) }),
  detail: a.detail.trim() || null,
  as_printed: null,
});

/** A hand-typed address whose district is neither read from its words nor picked: the server would refuse it. */
export const lacksDistrict = (a: AddrDraft | null) => Boolean(a && !a.juso && !a.district && !district(a.road).sgg_nm);

/** A district picked from the administrative-district list: its code, and its names read from its label. */
function picked(ref: CodeRef) {
  const { si_nm, sgg_nm } = district(ref.label);
  const words = ref.label.trim().split(/\s+/);
  const last = words[words.length - 1]!;
  const emd = words.length > 1 && !(sgg_nm ?? "").split(" ").includes(last) ? last : null;
  return { si_nm, sgg_nm, emd_nm: emd, adm_cd: ref.code };
}
