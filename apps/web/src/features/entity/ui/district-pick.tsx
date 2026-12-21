import { t } from "@console/i18n";
import type { AddrDraft } from "../domain/draft";
import { lacksDistrict } from "../../../reference/entity/domain/address";
import { RefPick } from "./ref-pick";

/**
 * The district of an address typed by hand while the address search was down (design §5): picked from the
 * administrative-district list, it gives the address its codes until the address is matched again. Required, with the
 * reason in place, when the typed words name no city, county or district: the server refuses such an address.
 */
export function DistrictPick({ a, onChange }: { a: AddrDraft | null; onChange: (a: AddrDraft) => void }) {
  if (!a || a.verified) return null;
  const unread = lacksDistrict(a);
  return <RefPick listKey="admin_region" qualified label={t("capture.field.district")} required={unread} error={unread ? t("capture.district.unread") : undefined} value={a.district ?? null} onChange={(district) => onChange({ ...a, district })} />;
}
