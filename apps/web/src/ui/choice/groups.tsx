// SPDX-License-Identifier: LicenseRef-Proprietary
import { flushSync } from "react-dom";
// oxlint-disable-next-line no-restricted-imports -- The one place that wraps them.
import { CheckboxGroup as AriaCheckboxGroup, RadioGroup as AriaRadioGroup, type CheckboxGroupProps, type RadioGroupProps } from "react-aria-components";

/*
 * React Aria's groups move the focus in the same press that chooses. Here the choice is drawn before that: a field
 * saved as it is left would write the old choice back.
 */
export const RadioGroup = ({ onChange, ...props }: RadioGroupProps & { onChange: (value: string) => void }) => (
  <AriaRadioGroup {...props} onChange={(value) => flushSync(() => onChange(value))} />
);
export const CheckboxGroup = ({ onChange, ...props }: CheckboxGroupProps & { onChange: (value: string[]) => void }) => (
  <AriaCheckboxGroup {...props} onChange={(value) => flushSync(() => onChange(value))} />
);
