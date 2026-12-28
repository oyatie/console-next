// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { STATUS_PAGE_URL } from "../lib/live/status-origin";
import { OutLink } from "../ui/out-link";

/** The address the consent page names for the same text. */
const PRIVACY_POLICY_URL = "https://cosskorea.com/privacy";
/** The phone number or mail address customers reach us at. Empty until it is decided: the line then stays away. */
const HELP_CONTACT: string = "";

/** What anybody may read before signing in; `status` is off where the page already links the status page. */
export function PublicLinks({ status }: { status: boolean }) {
  return (
    <div className="row muted">
      <OutLink href={PRIVACY_POLICY_URL}>{t("auth.setup.consent.policy")}</OutLink>
      {status && <OutLink href={STATUS_PAGE_URL}>{t("live.statusPage")}</OutLink>}
      {HELP_CONTACT}
    </div>
  );
}
