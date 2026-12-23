// SPDX-License-Identifier: LicenseRef-Proprietary
export type SheetGridPasteResult = { applied: number; readOnly: number; outside: number; kept: number };
type PasteCell = { readOnly?: boolean; keepOnPaste?: boolean };

/**
 * Writes a pasted block from (r, c) and counts what it skips; a block of more than one cell (`many`) leaves a kept cell. A blank
 * clears the cell under it, as in a spreadsheet, unless the grid skips blanks; a blank that cannot land loses nothing, so
 * it is not counted.
 */
export function pasteBlock<R>(block: readonly (readonly string[])[], r: number, c: number, rows: readonly R[],
  cellAt: (row: R, r: number, c: number) => PasteCell | undefined, write: (row: R, c: number, value: string) => void, skipBlanks = false,
  many = block.length > 1 || (block[0]?.length ?? 0) > 1) {
  const result: SheetGridPasteResult = { applied: 0, readOnly: 0, outside: 0, kept: 0 };
  block.forEach((line, dr) => line.forEach((v, dc) => {
    const blank = v.trim() === "";
    if (blank && skipBlanks) return;
    const row = rows[r + dr], cell = row === undefined ? undefined : cellAt(row, r + dr, c + dc);
    const skipped = !cell ? "outside" : cell.readOnly ? "readOnly" : many && cell.keepOnPaste ? "kept" : null;
    if (!skipped) { write(row!, c + dc, v); result.applied++; }
    else if (!blank) result[skipped]++;
  }));
  return result;
}
