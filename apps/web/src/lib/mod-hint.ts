// SPDX-License-Identifier: LicenseRef-Proprietary
import { isApple, modChord } from "./pure/keys";

/** `modChord` for the system this page runs on. Outside a page it reads Ctrl: Node has a navigator too, naming the machine a test runs on. */
export const modHint = (key: string) => modChord(key, typeof document === "undefined" ? undefined : navigator);

/** A press with the right button. On Apple's systems a press with Ctrl is one too; elsewhere that is an ordinary press. */
export const isRightPress = (e: { button: number; ctrlKey: boolean }) => e.button === 2 || (e.ctrlKey && isApple(navigator));
