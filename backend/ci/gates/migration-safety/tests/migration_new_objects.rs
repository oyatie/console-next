// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a migration may do to the objects it creates itself, and may not do to one that already exists.
#[path = "support/migration_class.rs"]
#[expect(dead_code, reason = "shared fixture also supports summary CLI tests")]
mod support;
#[macro_use]
#[path = "support/expand.rs"]
mod expand;

fixture!(
    new_table_rls,
    true,
    "CREATE TABLE sample (id uuid); ALTER TABLE sample ENABLE ROW LEVEL SECURITY; ALTER TABLE sample FORCE ROW LEVEL SECURITY; CREATE POLICY org_isolation ON sample USING (id = current_setting('app.id')::uuid) WITH CHECK (id = current_setting('app.id')::uuid);"
);
fixture!(
    new_table_revoke,
    true,
    "CREATE TABLE public.sample (id uuid); REVOKE ALL PRIVILEGES ON TABLE public.sample FROM PUBLIC, console_rt; GRANT SELECT ON public.sample TO console_rt;"
);
fixture!(
    new_function_revoke,
    true,
    "CREATE FUNCTION public.sample() RETURNS int LANGUAGE SQL AS $$ SELECT 1; $$; REVOKE ALL ON FUNCTION public.sample() FROM PUBLIC;"
);
fixture!(
    new_objects_together,
    true,
    "CREATE TABLE sample (id int); CREATE FUNCTION sample_guard() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RETURN NEW; END; $$; REVOKE ALL ON sample FROM PUBLIC; CREATE POLICY visible ON sample USING (true);"
);
fixture!(
    new_table_partial_unique_index,
    true,
    "CREATE TABLE sample (code text, valid_to date); CREATE UNIQUE INDEX sample_current ON sample(code) WHERE valid_to IS NULL;"
);
fixture!(
    new_table_trigger,
    true,
    "CREATE TABLE sample (id int); CREATE TRIGGER sample_append_only BEFORE UPDATE OR DELETE ON sample FOR EACH ROW EXECUTE FUNCTION existing_guard();"
);
fixture!(
    new_table_seed,
    true,
    "CREATE TABLE public.sample (code text); INSERT INTO public.sample (code) VALUES ('a'), ('b');"
);
fixture!(
    new_table_with_its_rls_indexes_triggers_and_seed,
    true,
    "CREATE TABLE sample (org_id uuid, code text, valid_to date); ALTER TABLE sample ENABLE ROW LEVEL SECURITY; ALTER TABLE sample FORCE ROW LEVEL SECURITY; CREATE POLICY org_isolation ON sample USING (org_id = current_setting('app.org_id')::uuid); REVOKE ALL ON sample FROM PUBLIC, console_rt; GRANT SELECT, INSERT ON sample TO console_rt; CREATE UNIQUE INDEX sample_current ON sample(org_id, code) WHERE valid_to IS NULL; CREATE TRIGGER sample_append_only BEFORE UPDATE OR DELETE ON sample FOR EACH ROW EXECUTE FUNCTION existing_guard(); INSERT INTO sample (org_id, code) SELECT id, 'default' FROM organizations; COMMENT ON TABLE sample IS 'catalog';"
);
fixture!(
    partial_unique_index,
    false,
    "CREATE UNIQUE INDEX u ON sample (note) WHERE note IS NOT NULL;"
);
fixture!(
    existing_trigger,
    false,
    "CREATE TRIGGER t BEFORE UPDATE ON sample FOR EACH ROW EXECUTE FUNCTION guard();"
);
fixture!(
    trigger_on_an_existing_table_beside_a_new_one,
    false,
    "CREATE TABLE fresh (id int); CREATE TRIGGER t AFTER INSERT ON sample FOR EACH ROW EXECUTE FUNCTION fresh_log();"
);
fixture!(
    existing_insert,
    false,
    "INSERT INTO sample (code) VALUES ('a');"
);
fixture!(
    existing_policy,
    false,
    "CREATE POLICY narrowed ON sample AS RESTRICTIVE USING (false);"
);
fixture!(
    existing_rls,
    false,
    "ALTER TABLE sample FORCE ROW LEVEL SECURITY;"
);
fixture!(
    conditional_table_revoke,
    false,
    "CREATE TABLE IF NOT EXISTS sample (id int); REVOKE SELECT ON sample FROM reader;"
);
fixture!(
    replacement_revoke,
    false,
    "CREATE OR REPLACE FUNCTION sample() RETURNS int AS $$ SELECT 1; $$ LANGUAGE SQL; REVOKE ALL ON FUNCTION sample() FROM reader;"
);
fixture!(
    existing_overload_revoke,
    false,
    "CREATE FUNCTION sample() RETURNS int AS $$ SELECT 1; $$ LANGUAGE SQL; REVOKE ALL ON FUNCTION sample(int) FROM reader;"
);
fixture!(
    different_schema_revoke,
    false,
    "CREATE TABLE fresh.sample (id int); REVOKE SELECT ON old.sample FROM reader;"
);
fixture!(
    quoted_name_revoke,
    false,
    "CREATE TABLE \"Sample\" (id int); REVOKE SELECT ON sample FROM reader;"
);
fixture!(
    quoted_case_revoke,
    false,
    "CREATE TABLE \"Sample\" (id int); REVOKE SELECT ON \"sample\" FROM reader;"
);
fixture!(
    quoted_case_policy,
    false,
    "CREATE TABLE \"Sample\" (id int); CREATE POLICY p ON \"sample\" USING (false);"
);
fixture!(
    mixed_revoke,
    false,
    "CREATE TABLE sample (id int); REVOKE SELECT ON sample, existing FROM reader;"
);
fixture!(
    late_create,
    false,
    "REVOKE SELECT ON sample FROM reader; CREATE TABLE sample (id int);"
);
