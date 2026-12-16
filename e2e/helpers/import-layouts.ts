import ExcelJS from "exceljs";

// Workbooks laid out the way HR teams actually keep them (IMPORT-2, decisions #25): a title and a blank line above the
// header, synonym labels, a sheet whose labels no catalog knows, a notes sheet, an empty sheet, 재직/휴직 columns.
// Every value is generated; resident registration numbers are synthetic (valid shape and check digit only).

const pad = (n: number, w: number) => String(n).padStart(w, "0");

/** A synthetic 주민등록번호 for a birth date and gender digit (1..8), with a valid check digit (never a real person's). */
export function rrn(birth: string, gender: 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8, serial: number) {
  const body = `${birth.slice(2, 4)}${birth.slice(5, 7)}${birth.slice(8, 10)}${gender}${pad(serial % 100000, 5)}`;
  const weights = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
  const sum = [...body].reduce((s, d, i) => s + Number(d) * weights[i]!, 0);
  return `${body.slice(0, 6)}-${body.slice(6)}${(11 - (sum % 11)) % 10}`;
}

/** A synthetic foreigner's registration number (gender digit 5..8) with the Ministry of Justice check digit it must carry. */
export function alienRrn(birth: string, gender: 5 | 6 | 7 | 8, serial: number) {
  const body = rrn(birth, gender, serial).replace("-", "").slice(0, 12);
  const sum = [...body].reduce((s, d, i) => s + Number(d) * [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5][i]!, 0);
  return `${body.slice(0, 6)}-${body.slice(6)}${((11 - (sum % 11)) % 10 + 2) % 10}`;
}

/**
 * A synthetic resident registration number drawn from `seed` (a made-up birth date, gender digit and serial with a valid check digit):
 * the same seed always gives the same number, so a re-import finds the same person. A new person is a name and a
 * registration number, so every builder gives each person one unless the row says otherwise (`rrn: ""`).
 */
export function rrnFor(seed: string, birth?: string) {
  let h = 0x811c9dc5; // FNV-1a offset basis
  for (const c of seed) h = Math.imul(h ^ c.codePointAt(0)!, 16777619) >>> 0;
  const year = 1960 + (h % 40), month = 1 + ((h >>> 6) % 12), day = 1 + ((h >>> 10) % 28);
  // A row's own birth date leads, so the number never disagrees with it.
  const born = birth && /^\d{4}-\d\d-\d\d$/.test(birth) ? birth : `${year}-${pad(month, 2)}-${pad(day, 2)}`;
  return rrn(born, ((born >= "2000" ? 3 : 1) + ((h >>> 15) % 2)) as 1 | 2 | 3 | 4, (h >>> 16) % 100000);
}

/**
 * The number a builder gives a row that names none: seeded by its employee number when it has one (a corrected name keeps it),
 * else by its name. shortcut: two numberless namesakes in one file share a number; give them `rrn` yourself.
 */
export const rowRrn = (r: { number?: string; name: string; birth?: string }) => rrnFor(r.number || `name:${r.name}`, r.birth);

// The header words of the sheets these builders write: name, employee number, birth date, registration number.
const [NAME, NUMBER, BIRTH, RRN] = ["성명", "사번", "생년월일", "주민등록번호"];

/**
 * `lines` with a registration number column after the header's last (the row naming the name column), one made-up
 * number per person (`rowRrn`, from the row's employee number, name and birth date). Lines with a number column
 * already are returned as they are.
 */
export function withRrn(lines: readonly (readonly unknown[])[]): unknown[][] {
  const at = lines.findIndex((line) => line.includes(NAME));
  const head = lines[at];
  // Either spelling of a registration number header (the short and the long) starts with the same two letters.
  if (!head || head.some((cell) => String(cell).includes(RRN.slice(0, 2)))) return lines.map((line) => [...line]);
  const col = (label: string) => head.indexOf(label);
  const text = (line: readonly unknown[], c: number) => (c < 0 || line[c] == null ? undefined : String(line[c]));
  return lines.map((line, i) => i < at ? [...line] : i === at ? [...line, RRN]
    : [...line.slice(0, head.length), ...Array(Math.max(0, head.length - line.length)).fill(""),
      // A line with no name (a totals line) is no person and gets no number.
      text(line, col(NAME)) ? rowRrn({ number: text(line, col(NUMBER)), name: text(line, col(NAME))!, birth: text(line, col(BIRTH)) }) : ""]);
}

/** One person as a roster row carries them. Empty strings are empty cells; `rrn: ""` leaves the number out. */
export type Row = {
  number?: string;
  name: string;
  unit?: string;
  position?: string;
  hired: string;
  birth?: string;
  status?: string;
  leaveType?: string;
  leaveStart?: string;
  leaveReturn?: string;
  rrn?: string;
};

/** A sheet with a title row and a blank row above its header (row 3), and synonym labels the catalog knows. */
export function titled(name: string, title: string, rows: readonly Row[]) {
  return {
    name,
    lines: [
      [title],
      [],
      ["사원번호", "성 명", "소속", "직위", "입사일자", "생년월일", "재직구분", "휴직구분", "휴직시작일", "복직예정일", "주민번호"],
      ...rows.map((r) => [r.number ?? "", r.name, r.unit ?? "", r.position ?? "", r.hired, r.birth ?? "", r.status ?? "", r.leaveType ?? "", r.leaveStart ?? "", r.leaveReturn ?? "", r.rrn ?? rowRrn(r)]),
    ],
  };
}

/** A site crew sheet whose labels no catalog knows: the import cannot find its header and asks for a mapping. */
export function crew(name: string, rows: readonly Row[]) {
  return {
    name,
    lines: [["투입 인력 현황"], ["No", "근로자", "투입현장", "투입일", "비고"], ...rows.map((r, i) => [i + 1, r.name, "A고객사 현장", r.hired, ""])],
  };
}

/** The plain layout: the header on row 1 with the standard labels. */
export function plain(name: string, rows: readonly Row[]) {
  return {
    name,
    lines: [
      ["사번", "성명", "부서", "직위", "입사일", "생년월일", "주민등록번호"],
      ...rows.map((r) => [r.number ?? "", r.name, r.unit ?? "", r.position ?? "", r.hired, r.birth ?? "", r.rrn ?? rowRrn(r)]),
    ],
  };
}

/** A notes sheet (free text, no header) and an empty sheet, as workbooks carry them. */
export const notes = (name: string) => ({ name, lines: [["작성자: 인사팀"], ["10월 입사자는 다음 달에 반영"], ["문의: 내선 1234"]] });
export const empty = (name: string) => ({ name, lines: [] as unknown[][] });

/** The workbook, sheets in order. */
export async function workbook(sheets: readonly { name: string; lines: readonly (readonly unknown[])[] }[]): Promise<Buffer> {
  const wb = new ExcelJS.Workbook();
  for (const s of sheets) {
    const sheet = wb.addWorksheet(s.name);
    for (const line of s.lines) sheet.addRow([...line]);
  }
  return Buffer.from(await wb.xlsx.writeBuffer());
}

/** `count` people numbered `${prefix}-0001…` with dates a roster would hold (3,000+ for the virtualised tables). */
export function many(prefix: string, count: number, units: readonly string[]): Row[] {
  const surnames = ["김", "이", "박", "최", "정", "강", "조", "윤", "장", "임"];
  const given = ["민준", "서연", "도윤", "지우", "하준", "서윤", "시우", "하은", "주원", "지민", "예준", "수아"];
  return Array.from({ length: count }, (_, i) => ({
    number: `${prefix}-${pad(i + 1, 4)}`,
    name: surnames[i % surnames.length]! + given[(i * 7) % given.length]!,
    unit: units[i % units.length]!,
    position: "사원",
    hired: `${2008 + (i % 18)}-${pad(((i * 5) % 12) + 1, 2)}-${pad(((i * 3) % 27) + 1, 2)}`,
    birth: `${1965 + (i % 35)}-${pad((i % 12) + 1, 2)}-${pad((i % 27) + 1, 2)}`,
    rrn: rrnFor(`${prefix}-${i}`, `${1965 + (i % 35)}-${pad((i % 12) + 1, 2)}-${pad((i % 27) + 1, 2)}`),
  }));
}
