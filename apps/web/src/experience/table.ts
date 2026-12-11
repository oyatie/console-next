// SPDX-License-Identifier: LicenseRef-Proprietary
import type { MessageId } from "@console/i18n";

type ExperienceEntry = {
  readonly id: "console";
  readonly label: MessageId;
};

// Console (Design D) is the single shipped experience.
export const experiences: readonly [ExperienceEntry] = [
  { id: "console", label: "account.experience.console" },
];

const DEFAULT_EXPERIENCE: ExperienceEntry = experiences[0];

export function resolveExperience(id?: string): ExperienceEntry {
  return experiences.find(experience => experience.id === id) ?? DEFAULT_EXPERIENCE;
}
