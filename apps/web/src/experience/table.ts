// SPDX-License-Identifier: LicenseRef-Proprietary
import type { MessageId } from "@console/i18n";

type ExperienceEntry = {
  readonly id: "baseline" | "console" | "warm-clear";
  readonly label: MessageId;
};

// No one chooses a style: Console is the only one a person or an organization lands on. Classic stays loadable for
// the emergency kill switch, and warm-clear for the gallery and the tests, which store it on the device.
export const experiences: readonly [ExperienceEntry, ...ExperienceEntry[]] = [
  { id: "baseline", label: "account.experience.baseline" },
  { id: "console", label: "account.experience.console" },
  { id: "warm-clear", label: "account.experience.warmClear" },
];

const DEFAULT_EXPERIENCE: ExperienceEntry = experiences[1]!;

export function resolveExperience(id?: string): ExperienceEntry {
  return experiences.find(experience => experience.id === id) ?? DEFAULT_EXPERIENCE;
}
