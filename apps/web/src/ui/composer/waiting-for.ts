// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useSyncExternalStore } from "react";
import { labelText } from "../field/label-text";

// A group of choices and a picker answer for the inputs inside them; a picker says its pick in `data-form-value`.
const WHOLE = '[role="radiogroup"], [data-checks], [data-rac][data-form-value]';

/** The labels, in reading order, of the fields a form still waits for: required and empty, or marked wrong. */
function waitingFor(form: Element) {
  const names = new Set<string>();
  for (const field of form.querySelectorAll<HTMLElement>(`${WHOLE}, input, select, textarea`)) {
    if (field.parentElement?.closest(WHOLE) || field.matches(":disabled, [data-disabled]")) continue;
    // A menu that is closing still holds the whole form shut as it opens; only a part shut inside the form is left out.
    if (form.contains(field.closest("[inert]"))) continue;
    const input = field.matches("input, select, textarea") ? (field as HTMLInputElement) : null;
    const wrong = field.matches('[aria-invalid="true"], [data-invalid]');
    const required = field.matches(':required, [aria-required="true"], [data-required]');
    const filled = field.dataset.formValue ?? (!input || /^(checkbox|radio)$/.test(input.type) ? field.matches(":checked") || field.querySelector(":checked") : input.value.trim());
    if (!wrong && !(required && !filled)) continue;
    // The label of a picker can stand outside it, or be its box's own name.
    const box = input ?? field.querySelector<HTMLInputElement>('[role="combobox"]');
    const label = box?.labels?.[0] ?? field.querySelector("label, span[id]");
    const name = label ? labelText(label) : (box ?? field).getAttribute("aria-label");
    if (name) names.add(name);
  }
  return [...names].join(", ");
}

/** The fields the form `id` waits for, read off the form itself: it cannot name one it does not show. Empty while not `on`. */
export function useWaitingFor(id: string, on: boolean) {
  const subscribe = useCallback((changed: () => void) => {
    const form = on && document.getElementById(id);
    if (!form) return () => undefined;
    const seen = new MutationObserver(changed);
    seen.observe(form, { subtree: true, childList: true, attributes: true });
    return () => seen.disconnect();
  }, [id, on]);
  return useSyncExternalStore(subscribe, () => {
    const form = on && document.getElementById(id);
    return form ? waitingFor(form) : "";
  }, () => "");
}
