// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { RecordRows } from "./rows";

const rows = [{ id: "1", name: "Yoon", role: "Lead" }];
const columns = [
  { header: "Name", card: "title" as const, cell: (r: (typeof rows)[number]) => r.name },
  { header: "Role", card: "fact" as const, cell: (r: (typeof rows)[number]) => r.role },
];

describe("RecordRows mobileLayout", () => {
  test("renders data-card attributes when mobileLayout is 'cards'", () => {
    const html = renderToStaticMarkup(
      <RecordRows label="Filings" rows={rows} rowId={r => r.id} columns={columns} mobileLayout="cards" />,
    );
    expect(html).toContain('data-card="title"');
    expect(html).toContain('data-card="fact"');
    expect(html).toContain('data-label="Role"');
  });

  test("renders data-card attributes when mobileLayout is 'console-cards'", () => {
    const html = renderToStaticMarkup(
      <RecordRows label="Records" rows={rows} rowId={r => r.id} columns={columns} mobileLayout="console-cards" />,
    );
    expect(html).toContain('data-card="title"');
    expect(html).toContain('data-card="fact"');
    expect(html).toContain('data-label="Role"');
  });
});
