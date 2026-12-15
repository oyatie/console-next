// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { koAttendanceHours } from "./attendance-hours/ko";

test("the Korean hours copy keeps the formal register and puts no fixed object particle after a value", () => {
  for (const [id, text] of Object.entries(koAttendanceHours)) {
    expect(text, id).not.toMatch(/(세요|해요|에요|예요)$/);
    // 을/를 after a placeholder reads wrong for half the values it takes: the sentence is built around it instead.
    expect(text, id).not.toMatch(/\}(을|를)/);
  }
});
