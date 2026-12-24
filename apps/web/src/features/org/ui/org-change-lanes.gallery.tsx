// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { OrgChangeLanes } from "./org-change-lanes";
import { Section } from "../../../gallery/Section";

export const order = 153;
const totals = { open: 2, mine: 3, approval: 0, ready: 1, done: 1, closed: 0, all: 3 };
export default function OrgChangeLanesGallery() {
  return <Section title={t("orgChange.list.title")}>
    <OrgChangeLanes view="open" routed totals={totals} failed={false} redrafts={0} />
    <OrgChangeLanes view="history" routed={false} failed={false} redrafts={undefined} />
    <OrgChangeLanes view="all" routed={false} failed redrafts={0} />
  </Section>;
}
