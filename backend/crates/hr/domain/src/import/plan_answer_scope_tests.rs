// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two legal entities, each with a Head Office and a Sales department: a department or
//! workplace answer given for one entity (or for rows that name none) never places the
//! other entity's people. Synthetic names only.

use uuid::Uuid;

use super::super::{World, row};
use crate::import::company_review::company_key;
use crate::import::names::answer_key;
use crate::import::plan::{Decisions, ImportRow, PlannedRow};

struct Org {
    world: World,
    decisions: Decisions,
    heads: [Uuid; 2],
    sales: [Uuid; 2],
}

/// Entity A and Entity B, both confirmed, each with its own Head Office and Sales.
fn org() -> Org {
    let mut world = World::new(vec![]);
    let heads = [Uuid::new_v4(), Uuid::new_v4()];
    let sales = [Uuid::new_v4(), Uuid::new_v4()];
    world.units.insert("Sales".into(), sales.to_vec());
    world
        .workplaces
        .insert("Head Office".into(), heads.to_vec());
    let mut decisions = Decisions::default();
    for (i, company) in ["Entity A", "Entity B"].into_iter().enumerate() {
        world.unit_workplaces.insert(sales[i], heads[i]);
        let key = company_key(&at("probe", company, None, None));
        decisions.company_map.insert(key.clone(), Some(heads[i]));
        world.company_workplaces.insert(key, vec![heads[i]]);
    }
    Org {
        world,
        decisions,
        heads,
        sales,
    }
}

fn at(key: &str, company: &str, unit: Option<&str>, workplace: Option<&str>) -> ImportRow {
    let mut input = row(key, Some(key), "Avery Stone");
    input.company = company.into();
    input.org_unit = unit.map(Into::into);
    input.workplace = workplace.map(Into::into);
    input
}

fn places(plan: &[PlannedRow]) -> Vec<Option<(Option<Uuid>, Option<Uuid>)>> {
    plan.iter()
        .map(|p| {
            p.new_person
                .as_ref()
                .map(|n| (n.org_unit_id, n.workplace_id))
        })
        .collect()
}

#[test]
fn one_department_name_in_both_entities_places_each_row_in_its_own() {
    let Org {
        world,
        mut decisions,
        heads: [a_head, b_head],
        sales: [a_sales, b_sales],
    } = org();
    let rows = [
        at("a1", "Entity A", Some("Sales"), Some("Head Office")),
        at("b1", "Entity B", Some("Sales"), Some("Head Office")),
    ];
    let own = vec![
        Some((Some(a_sales), Some(a_head))),
        Some((Some(b_sales), Some(b_head))),
    ];
    assert_eq!(places(&world.plan(&rows, &decisions)), own);
    // An answer given for rows that name no entity changes neither.
    decisions.unit_map.insert("Sales".into(), Some(a_sales));
    assert_eq!(places(&world.plan(&rows, &decisions)), own);
}

#[test]
fn a_workplace_answer_for_rows_without_an_entity_never_places_an_entitys_people() {
    let Org {
        world,
        mut decisions,
        heads: [a_head, b_head],
        ..
    } = org();
    let mut former = at("b2", "Entity B", None, Some("Head Office"));
    former.exit_date = Some("2025-12-31".into());
    let rows = [
        at("n1", "", None, Some("Head Office")),
        at("b1", "Entity B", None, Some("Head Office")),
        former,
    ];
    // The entity-less row asks which Head Office; the operator answers A's.
    let asked = world.plan(&rows, &decisions);
    assert_eq!(asked[0].workplace_name.as_deref(), Some("Head Office"));
    decisions
        .workplace_map
        .insert("Head Office".into(), Some(a_head));
    let plan = world.plan(&rows, &decisions);
    let got: Vec<_> = plan
        .iter()
        .map(|p| p.new_person.as_ref().map(|n| n.workplace_id))
        .collect();
    assert_eq!(
        got,
        vec![Some(Some(a_head)), Some(Some(b_head)), Some(Some(b_head))]
    );
}

#[test]
fn an_answer_naming_another_entitys_workplace_is_not_applied() {
    let Org {
        world,
        mut decisions,
        heads: [a_head, b_head],
        ..
    } = org();
    let mut former = at("b2", "Entity B", None, Some("Elsewhere"));
    former.exit_date = Some("2025-12-31".into());
    let rows = [at("b1", "Entity B", None, Some("Elsewhere")), former];
    // B's own question answered with A's workplace (the candidates span the tenant).
    let key = answer_key(&rows[0], "Elsewhere", false);
    decisions.workplace_map.insert(key, Some(a_head));
    let plan = world.plan(&rows, &decisions);
    for p in &plan {
        let at = p.new_person.as_ref().map(|n| n.workplace_id);
        assert_ne!(at, Some(Some(a_head)), "{p:?}");
        assert_ne!(at, Some(Some(b_head)), "{p:?}");
        assert_eq!(p.refusal_code, None, "{p:?}");
    }
    // The current one is asked about again; a former one is never asked about its place.
    assert_eq!(plan[0].workplace_name.as_deref(), Some("Elsewhere"));
}

#[test]
fn a_department_answer_for_rows_without_an_entity_never_moves_an_entitys_people() {
    let Org {
        world,
        mut decisions,
        heads: [a_head, b_head],
        sales: [a_sales, b_sales],
    } = org();
    decisions.unit_map.insert("Sales".into(), Some(a_sales));
    for answer in ["follow_unit", "follow_workplace"] {
        decisions
            .group_answers
            .insert("workplace_conflict".into(), answer.into());
        for workplace in [Some("Head Office"), None] {
            let rows = [at("b1", "Entity B", Some("Sales"), workplace)];
            let got = places(&world.plan(&rows, &decisions));
            assert_eq!(
                got,
                vec![Some((Some(b_sales), Some(b_head)))],
                "{answer} {workplace:?}"
            );
            assert_ne!(got[0].and_then(|p| p.1), Some(a_head));
        }
    }
}

#[test]
fn a_department_answer_naming_another_entitys_unit_is_not_applied() {
    let Org {
        world,
        mut decisions,
        heads: [_, b_head],
        sales: [a_sales, b_sales],
    } = org();
    for workplace in [Some("Head Office"), None] {
        let rows = [at("b1", "Entity B", Some("Sales"), workplace)];
        // B's own question answered with A's Sales (the candidates span the tenant).
        let key = answer_key(&rows[0], "Sales", true);
        decisions.unit_map.insert(key, Some(a_sales));
        let plan = world.plan(&rows, &decisions);
        assert_eq!(plan[0].refusal_code, None, "{:?}", plan[0]);
        assert_eq!(places(&plan), vec![Some((Some(b_sales), Some(b_head)))]);
    }
}

#[test]
fn a_department_cell_naming_the_rows_workplace_places_the_person_there_without_a_question() {
    let Org {
        mut world,
        decisions,
        heads: [a_head, b_head],
        ..
    } = org();
    let annex = Uuid::new_v4();
    world.workplaces.insert("Annex".into(), vec![annex]);
    let rows = [
        at("a1", "Entity A", Some("Head Office"), None),
        at("a2", "Entity A", Some("Head Office"), Some("Head Office")),
        at("n1", "", Some("Annex"), None),
        // Two entities' Head Office, and no entity to settle it: asked, never picked.
        at("n2", "", Some("Head Office"), None),
        // Another entity's workplace is never taken: B has no Annex.
        at("b1", "Entity B", Some("Annex"), None),
    ];
    let plan = world.plan(&rows, &decisions);
    let placed = |p: &PlannedRow| {
        let n = p.new_person.as_ref().unwrap();
        (
            n.org_unit_id,
            n.workplace_id,
            n.unplaced_reason,
            p.unit_name.clone(),
        )
    };
    assert_eq!(placed(&plan[0]), (None, Some(a_head), None, None));
    assert_eq!(placed(&plan[1]), (None, Some(a_head), None, None));
    assert_eq!(placed(&plan[2]), (None, Some(annex), None, None));
    assert_eq!(
        placed(&plan[3]),
        (None, None, Some("unit_unknown"), Some("Head Office".into()))
    );
    // B's own one workplace, never A's Annex.
    assert_eq!(placed(&plan[4]).1, Some(b_head));
    assert_eq!(plan[4].unit_name.as_deref(), Some("Annex"));
}
