// SPDX-License-Identifier: LicenseRef-Proprietary
import { useContext, type ComponentProps } from "react";
import { ComboBoxStateContext, Input, type Key } from "react-aria-components";
import { isImeKey, leaveImeKey } from "../../lib/pure/ime";

const plain = (text: string) => text.replace(/\s/g, "").toLowerCase();

/**
 * A picker's text field, inside its ComboBox. Enter takes the only match without an arrow key first. Only while that match
 * says what was typed: a list still waiting for the answer to the last letters shows the match of the letters before.
 * `textOf` is what a match says where that is more than its name; empty takes nothing.
 */
export function PickerInput({ textOf, ...props }: Omit<ComponentProps<typeof Input>, "onKeyDownCapture"> & { textOf?: (key: Key) => string }) {
  const state = useContext(ComboBoxStateContext);
  return <Input {...props} onKeyDownCapture={(e) => {
    leaveImeKey(e);
    if (e.key !== "Enter" || isImeKey(e) || !state?.isOpen || state.selectionManager.focusedKey != null) return;
    const [only, other] = state.collection.getKeys();
    const typed = plain(state.inputValue);
    if (only === undefined || other !== undefined || !typed || state.selectionManager.isSelected(only)) return;
    if (!plain(textOf?.(only) ?? state.collection.getItem(only)?.textValue ?? "").includes(typed)) return;
    e.preventDefault();
    e.stopPropagation();
    state.selectionManager.select(only);
  }} />;
}
