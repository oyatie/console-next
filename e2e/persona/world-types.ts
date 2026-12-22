// SPDX-License-Identifier: LicenseRef-Proprietary

/** Who acts in the audit: the tenant's first operator (builds the world), the group admin, and two local admins. */
export const specialists = ["hr", "payroll", "manager", "approver", "auditor", "employee"] as const;
export type Specialist = typeof specialists[number];
export type Who = "owner" | "A" | "B" | "Bdept" | Specialist;

export type Person = { id: string; number: string; name: string; workplace: string; unit: string };
type Place = { id: string; name: string; entity: string; branch: string };
type Unit = { id: string; name: string; workplace: string };

/**
 * The synthetic group the persona specs share. Every name is Latin and unique in the tenant, so a leak scan can match
 * a name as a whole word; every id is what the server assigned.
 */
export type World = {
  /** The vendor passkey's credential this world was built under: a different one means the database was reset. */
  vendor: string;
  slug: string;
  entities: { id: string; name: string }[];
  workplaces: Place[];
  units: Unit[];
  people: Person[];
  /** Account ids: the personas, and `outside`, an employee account in another workplace that holds no grant. */
  accounts: Record<Exclude<Who, "owner"> | "outside", string>;
  /** The personas' own person records: A works at the head workplace, B and Bdept inside their own scopes. */
  self: Record<Exclude<Who, "owner">, string>;
  /** Persona B holds the group role over `workplace`; Bdept holds it over `unit`, a department inside it. */
  scopes: { B: { workplace: string }; Bdept: { unit: string } };
  /** The payroll run's attribution month (the month the audit reads payroll in), YYYY-MM. */
  month: string;
  /** The previous month, fully past: every weekday has an attendance entry for everyone, and it is still open. */
  attendanceMonth: string;
  payroll: { runs: { id: string; entity: string }[] };
  /**
   * Records made by the world that the scope suite reads by id: `approvals` (org changes, `name` the proposed
   * department), `imports` (roster import runs, `workplace` the comma-joined workplaces whose people the run holds).
   */
  records: Record<string, { id: string; workplace: string; name?: string }[]>;
  /** One line per operations seed step: reached, or failed with the server's answer. */
  seeded: string[];
};
