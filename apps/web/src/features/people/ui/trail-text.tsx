// SPDX-License-Identifier: LicenseRef-Proprietary
// The words of a checklist's lines. Kept apart from the history's words, which the registration forms never load.
import { isMessageId, t } from "@console/i18n";
import { domainText, levelText } from "../../../reference/authz/present";

export const trailItemLabel = (id: string | null, fallback: string) => { const known = ["lifecycle.trail.record", "lifecycle.trail.documents", "lifecycle.trail.filing", "lifecycle.trail.accessReview", "lifecycle.trail.documents.hire", "lifecycle.trail.documents.appoint", "lifecycle.trail.documents.leave_start", "lifecycle.trail.documents.leave_return", "lifecycle.trail.documents.contract", "lifecycle.trail.documents.group_transfer_hire"] as const; const key = known.find((candidate) => candidate === id); return key ? t(key) : (id?.startsWith("lifecycle.trail.documents.") || id?.startsWith("enum.checklistItem.")) && isMessageId(id) ? t(id) : fallback; };
export const trailText = (id: string) => isMessageId(id) ? t(id) : id;
export const ownerLabel = (line: string) => { const [domain, level] = line.split("."); return `${domainText(domain ?? "")} ${level === "edit" || level === "approve" ? levelText(level) : level ?? ""}`; };
