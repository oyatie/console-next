// SPDX-License-Identifier: LicenseRef-Proprietary
/** Rows of a sheet pasted where one person is typed, on their way to the import. In memory only: they are people's details. */
let rows = "";
export const handRows = (text: string) => { rows = text; };
export const handedRows = () => rows;
