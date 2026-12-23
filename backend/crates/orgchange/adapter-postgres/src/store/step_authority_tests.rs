// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use std::cell::Cell;
use std::collections::BTreeSet;

/// Grants as (action, node) pairs; counts every decision it is asked for.
struct Grants {
    allowed: BTreeSet<(String, NodeRef)>,
    foreign: BTreeSet<NodeRef>,
    asked: Cell<usize>,
}

impl Decide for Grants {
    fn decide(&self, action: &str, node: NodeRef) -> bool {
        self.asked.set(self.asked.get() + 1);
        self.allowed.contains(&(action.to_owned(), node))
    }
    fn knows(&self, node: NodeRef) -> bool {
        !self.foreign.contains(&node)
    }
}

fn grants(allowed: &[(&str, NodeRef)]) -> Grants {
    Grants {
        allowed: allowed.iter().map(|(a, n)| ((*a).to_owned(), *n)).collect(),
        foreign: BTreeSet::new(),
        asked: Cell::new(0),
    }
}

fn department() -> NodeRef {
    NodeRef {
        kind: NodeKind::Department,
        id: Uuid::new_v4(),
    }
}

fn tenant(org: OrgId) -> NodeRef {
    NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    }
}

#[test]
fn a_tenant_wide_reviewer_holds_any_request_with_one_decision_per_action() {
    let org = OrgId::new();
    let facts = grants(&[(READ, tenant(org)), (APPROVE, tenant(org))]);
    let mut reviewer = Reviewer::new(&facts, org);
    // A dissolved or unplaced unit has no path to the tenant, so Cedar alone denies it.
    for _ in 0..50 {
        let request = RequestNodes::from([department(), department()]);
        assert!(reviewer.holds(&request, None));
    }
    assert_eq!(facts.asked.get(), 2);
}

#[test]
fn a_scoped_reviewer_needs_every_node_and_decides_each_node_once() {
    let org = OrgId::new();
    let (inside, outside) = (department(), department());
    let facts = grants(&[(READ, inside), (APPROVE, inside)]);
    let mut reviewer = Reviewer::new(&facts, org);
    for _ in 0..20 {
        assert!(reviewer.holds(&RequestNodes::from([inside]), None));
        assert!(!reviewer.holds(&RequestNodes::from([inside, outside]), None));
        assert!(!reviewer.holds(&RequestNodes::new(), None));
    }
    // The tenant node and each request node, per action.
    assert!(facts.asked.get() <= 6, "{} decisions", facts.asked.get());
}

#[test]
fn a_required_grant_is_checked_like_approval() {
    let org = OrgId::new();
    let unit = department();
    let facts = grants(&[
        (READ, tenant(org)),
        (APPROVE, tenant(org)),
        ("pay::approve", unit),
    ]);
    let mut reviewer = Reviewer::new(&facts, org);
    assert!(reviewer.holds(&RequestNodes::from([unit]), Some("pay::approve")));
    assert!(!reviewer.holds(
        &RequestNodes::from([unit, department()]),
        Some("pay::approve")
    ));
}

#[test]
fn a_node_the_tenant_does_not_hold_denies_even_a_tenant_wide_reviewer() {
    let org = OrgId::new();
    let (own, elsewhere) = (department(), department());
    let mut facts = grants(&[(READ, tenant(org)), (APPROVE, tenant(org))]);
    facts.foreign.insert(elsewhere);
    let mut reviewer = Reviewer::new(&facts, org);
    assert!(reviewer.holds(&RequestNodes::from([own]), None));
    assert!(!reviewer.holds(&RequestNodes::from([own, elsewhere]), None));
    // A request whose units are named by label reaches no node: only the tenant decides it.
    assert!(reviewer.holds(&RequestNodes::new(), None));
}
