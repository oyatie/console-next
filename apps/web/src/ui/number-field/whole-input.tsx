// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, useState, type ComponentProps } from "react";
import { TextInput } from "../field/text-input";
import { useArrival } from "./use-arrival";
import { typedWhole, wholeText } from "./whole-amount";

type BoxProps = Omit<ComponentProps<typeof TextInput>, "ref" | keyof ReturnType<typeof useArrival>["arrival"]>;

/**
 * A box for a whole amount inside a form that keeps its own text: grouped at rest once it reads as one, and otherwise
 * exactly as typed or pasted. The form reads it with `wholeOf` and refuses what that cannot read, so nothing is dropped unseen.
 */
export function WholeInput({ value, onValue, ...rest }: Omit<BoxProps, "value" | "onChange"> & { value: string; onValue: (text: string) => void }) {
  const input = useRef<HTMLInputElement>(null);
  const { focused, arrival } = useArrival(input);
  // Text rewritten between two keys moves the caret, and the next digit lands in another place: it stays as typed until the box is left.
  const [typed, setTyped] = useState("");
  const shown = !focused ? wholeText(value) : typedWhole(typed) === value ? typed : value;
  return <TextInput {...rest} {...arrival} ref={input} className="num" inputMode="numeric" value={shown}
    onFocus={() => { if (!focused) setTyped(""); arrival.onFocus(); }}
    onChange={(e) => { setTyped(e.target.value); onValue(typedWhole(e.target.value)); }} />;
}

/** A plain box for a figure (a signed amount, hours, days) that is typed over like the amounts are. */
export function FigureInput(props: BoxProps) {
  const input = useRef<HTMLInputElement>(null);
  return <TextInput {...props} {...useArrival(input).arrival} ref={input} />;
}
