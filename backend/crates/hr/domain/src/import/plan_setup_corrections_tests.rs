// SPDX-License-Identifier: LicenseRef-Proprietary
//! Before go-live a re-uploaded form corrects a person's name and hire date; after go-live (and
//! for a name no registration number confirms) the row is refused and names the person.

use super::super::{World, person, row};
use crate::import::plan::Decisions;

fn confirmed(
    world: &World,
    setup: bool,
    name: &str,
    hire: &str,
) -> crate::import::plan::PlannedRow {
    let mut world = World::new(world.people.clone());
    world.setup = setup;
    let mut file = row("a", Some("E-1"), name);
    file.hire_date = Some(hire.into());
    world.plan(&[file], &Decisions::default()).remove(0)
}

fn on_file() -> World {
    let mut kim = person("E-1", "Kim Il", "ACTIVE");
    kim.rrn_hmac_v2 = Some(b"rrn:a".to_vec());
    World::new(vec![kim])
}

#[test]
fn in_setup_a_new_name_and_hire_date_are_corrections_of_the_person() {
    let world = on_file();
    let planned = confirmed(&world, true, "Kim Ilsu", "2019-07-08");
    assert_eq!(
        (planned.outcome, planned.refusal_code, planned.employee_id),
        ("update", None, Some(world.people[0].id))
    );
    let diff: Vec<_> = (planned.diff.iter())
        .map(|c| (c.field, c.from.as_deref(), c.to.as_str()))
        .collect();
    assert_eq!(
        diff,
        [
            ("name", Some("Kim Il"), "Kim Ilsu"),
            ("hire_date", Some("2024-03-04"), "2019-07-08")
        ]
    );
}

#[test]
fn after_go_live_or_without_a_confirming_number_the_row_is_refused_and_names_the_person() {
    let world = on_file();
    for (setup, name, hire, field) in [
        (false, "Kim Il", "2019-07-08", "hire_date"),
        (false, "Kim Ilsu", "2024-03-04", "name"),
    ] {
        let planned = confirmed(&world, setup, name, hire);
        assert_eq!(
            (
                planned.refusal_code,
                planned.refusal_field,
                planned.employee_id
            ),
            (
                Some("identity_mismatch"),
                Some(field),
                Some(world.people[0].id)
            )
        );
    }
    // Someone who came in with no hire date gets the file's.
    let mut undated = on_file();
    undated.people[0].period_starts.clear();
    let planned = confirmed(&undated, true, "Kim Il", "2019-07-08");
    let diff: Vec<_> = (planned.diff.iter())
        .map(|c| (c.field, c.from.as_deref(), c.to.as_str()))
        .collect();
    assert_eq!(diff, [("hire_date", None, "2019-07-08")]);
    // A pending hire whose corrected date has already come is started, not corrected.
    let mut pending = person("E-1", "Kim Il", "PRE_HIRE");
    pending.rrn_hmac_v2 = Some(b"rrn:a".to_vec());
    let planned = confirmed(&World::new(vec![pending]), true, "Kim Il", "2019-07-08");
    assert_eq!(planned.refusal_field, Some("hire_date"));
    // Swapped registration numbers (no employee number): never a rename.
    let mut swapped = row("a", None, "Kim Ilsu");
    swapped.hire_date = Some("2024-03-04".into());
    let mut setup = World::new(world.people.clone());
    setup.setup = true;
    let planned = setup.plan(&[swapped], &Decisions::default()).remove(0);
    assert_eq!(planned.refusal_field, Some("name"));
    // A number that does not confirm the person: a new name is not theirs.
    let mut unsealed = World::new(vec![person("E-1", "Kim Il", "ACTIVE")]);
    unsealed.setup = true;
    let planned = confirmed(&unsealed, true, "Kim Ilsu", "2024-03-04");
    assert_eq!(planned.refusal_field, Some("name"));
}
