// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { STATUS_PAGE_URL } from "../lib/live/status-origin";

/** The address the consent page names for the same text. */
const PRIVACY_POLICY_URL = "https://cosskorea.com/privacy";
/** The phone number or mail address customers reach us at. Empty until it is decided: the line then stays away. */
const HELP_CONTACT: string = "";

/** What anybody may read before signing in; `status` is off where the page already links the status page. */
export function PublicLinks({ status }: { status: boolean }) {
  return (
    <div className="row muted">
      <a href={PRIVACY_POLICY_URL} target="_blank" rel="noopener noreferrer">{t("auth.setup.consent.policy")}</a>
      {status && <a href={STATUS_PAGE_URL} target="_blank" rel="noopener noreferrer">{t("live.statusPage")}</a>}
      {HELP_CONTACT}
    </div>
  );
}
