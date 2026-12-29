// SPDX-License-Identifier: LicenseRef-Proprietary
import { flushSync } from "react-dom";
// oxlint-disable-next-line no-restricted-imports -- The one place that wraps it.
import { CheckboxGroup as AriaCheckboxGroup, type CheckboxGroupProps } from "react-aria-components";

/** Draws the choice before the focus moves, as `radio-group.tsx` does. A file of its own: a page of radios loads no boxes. */
export const CheckboxGroup = ({ onChange, ...props }: CheckboxGroupProps & { onChange: (value: string[]) => void }) => (
  <AriaCheckboxGroup {...props} onChange={(value) => flushSync(() => onChange(value))} />
);
