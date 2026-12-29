// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use crate::schedule::org::Unit;
use console_attendance_domain::schedule::winner;
use std::time::{Duration, Instant};
use time::macros::date;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn person(n: u128) -> Person {
    Person {
        id: id(n),
        name: String::new(),
        number: None,
        legal_entity_id: Some(id(n % 50)),
        workplace_id: Some(id(n % 550)),
        unit: Some(id(900)),
        crew: Some(id(910)),
    }
}

fn layer(index: u128, level: Level, scope: u128) -> StoredLayer {
    StoredLayer {
        id: id(index),
        level,
        scope_id: id(scope),
        pattern_id: id(index + 100_000),
        from: date!(2026 - 01 - 01),
        to: None,
        version: 1,
        rotation_start: None,
        start_choice: None,
        temporary: false,
    }
}

fn hierarchy() -> OrgModel {
    let mut org = OrgModel::default();
    for n in 900..=902 {
        org.units.insert(
            id(n),
            Unit {
                name: String::new(),
                parent: Some(id(n + 1)),
                is_site: n == 902,
                workplace: None,
            },
        );
    }
    org
}

#[test]
fn preserves_ties_half_open_dates_ancestry_and_department_cycle_depth() {
    let mut org = hierarchy();
    let mut p = person(17);
    let mut personal = layer(3, Level::Person, 17);
    personal.from = date!(2026 - 03 - 01);
    personal.to = Some(date!(2026 - 04 - 01));
    personal.rotation_start = Some(date!(2026 - 02 - 26));
    personal.start_choice = Some(2);
    let index = LayerIndex::from(vec![
        layer(1, Level::Department, 901),
        layer(2, Level::Department, 900),
        personal,
        layer(4, Level::Department, 900),
        layer(5, Level::Department, 902),
        layer(6, Level::Crew, 911),
    ]);
    let refs = index.for_person(&org, &p);
    assert_eq!(
        refs.iter().map(|r| (r.id, r.depth)).collect::<Vec<_>>(),
        [(id(1), 1), (id(2), 0), (id(3), 0), (id(4), 0)]
    );
    assert_eq!(refs[2].start_choice, Some(2));
    assert_eq!(refs[2].rotation_start, Some(date!(2026 - 02 - 26)));
    for (day, expected) in [
        (date!(2026 - 02 - 28), 2),
        (date!(2026 - 03 - 01), 3),
        (date!(2026 - 04 - 01), 2),
    ] {
        assert_eq!(winner(&refs, day).map(|r| r.id), Some(id(expected)));
    }
    if let Some(unit) = org.units.get_mut(&id(901)) {
        unit.parent = Some(id(900));
    }
    assert_eq!(index.for_person(&org, &p), refs);
    p.unit = None;
    p.crew = Some(id(911));
    let transferred = index.for_person(&org, &p);
    assert_eq!(
        winner(&transferred, date!(2026 - 04 - 01)).map(|r| r.id),
        Some(id(6))
    );
}

// Reference the old full scan, including different levels sharing one UUID.
fn scan(index: &LayerIndex, org: &OrgModel, person: &Person) -> Vec<(Uuid, u8)> {
    let chain = person.unit.map(|unit| org.chain(unit)).unwrap_or_default();
    index
        .iter()
        .filter_map(|layer| {
            let scope = Some(layer.scope_id);
            let depth = match layer.level {
                Level::Person => (layer.scope_id == person.id).then_some(0),
                Level::Crew => (scope == person.crew).then_some(0),
                Level::Department => chain
                    .iter()
                    .find(|(unit, _)| *unit == layer.scope_id)
                    .map(|(_, depth)| *depth),
                Level::Workplace => (scope == person.workplace_id).then_some(0),
                Level::LegalEntity => (scope == person.legal_entity_id).then_some(0),
            }?;
            Some((layer.id, depth))
        })
        .collect()
}

#[test]
fn sparse_matches_agree_with_the_scan_after_placement_changes_at_enterprise_size() {
    let org = hierarchy();
    let mut rows = vec![
        layer(1, Level::Department, 900),
        layer(2, Level::Department, 901),
        layer(3, Level::Crew, 910),
    ];
    rows.extend((0..550).map(|n| layer(n + 1_000, Level::Workplace, n)));
    rows.extend((0..50).map(|n| layer(n + 2_000, Level::LegalEntity, n)));
    rows.extend((0..50_000).map(|n| layer(n + 3_000, Level::Person, n)));
    let build = Instant::now();
    let index = LayerIndex::from(rows);
    let construction = build.elapsed();
    let (mut indexed, mut scanned) = (Duration::ZERO, Duration::ZERO);
    let mut probes = 0;
    for n in (0..50_000).step_by(997) {
        let before = person(n);
        let mut after = person(n + 1);
        after.id = before.id;
        after.crew = None;
        after.unit = Some(id(901));
        for p in [before, after] {
            let start = Instant::now();
            let actual = index
                .for_person(&org, &p)
                .into_iter()
                .map(|r| (r.id, r.depth))
                .collect::<Vec<_>>();
            indexed += start.elapsed();
            let start = Instant::now();
            let reference = scan(&index, &org, &p);
            scanned += start.elapsed();
            assert_eq!(actual, reference);
            probes += 1;
        }
    }
    eprintln!(
        "schedule matches: probes={probes} construction={construction:?} indexed={indexed:?} scan={scanned:?}"
    );
}
