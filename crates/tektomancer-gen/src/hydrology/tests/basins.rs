//! What the accepted tree, the basin hierarchy and the spill binding refuse.
use super::*;
use crate::hydrology::saddles::Node;
use tektomancer_core::hydrology::ReceivingAccount;

/// Cells 17, 19 and 21 are closed, 20 drains to 19 and 22 to the sea.
fn pits() -> World {
    World::draw(PITS, 0, 0)
}

#[test]
fn the_tree_needs_finished_routing() {
    let changes = changes! { c: Chain =>
        "not fresh unclassified terrain": c.routing.edit(0, |b| b[4..8].fill(0));
    };
    refuses(&pits().before("sea"), Chain::flood, changes);
    let changes = changes! { c: Chain =>
        "unresolved receiver owner": c.routing.edit(20, |b| b[8..12].fill(255));
        "unresolved receiver": c.routing.edit(20, |b| b[12] = 255);
        "invalid closed terminal": c.routing.edit(17, |b| b[8] = 19);
        "invalid marine terminal": c.routing.edit(7, |b| b[8] = 15);
        "invalid export terminal": c.routing.edit(0, |b| (b[12], b[8]) = (10, 1));
        "saddle ownership": c.routing.edit(20, |b| b[8] = 18), c.routing.edit(16, |b| b[0] = 0),
            c.routing.edit(22, |b| b[8] = 6);
    };
    refuses(&pits().before("saddles"), Chain::accept, changes);
}

#[test]
fn the_hierarchy_checks_minima_saddles_and_witnesses() {
    let changes = changes! { c: Chain =>
        "reservation exhausted": c.minima.resize(41, c.minima[0]);
        "minimum count/order/extent": c.minima.swap(0, 1), c.minima[1] = c.minima[0],
            c.minima[2].at = cell(40);
        "too many MST edges": c.edges.push(c.edges[2]);
        "MST witness/order": c.edges[0].to = None, c.edges.swap(0, 1), c.edges[1] = c.edges[0];
        "unknown closed terminal": c.edges[0].left = Node::Closed(cell(18)),
            c.minima[1].at = cell(18);
        "cycle in accepted MST": c.edges[1] = Saddle { sill_mm: 9, ..c.edges[0] };
        "MST does not reach exterior": c.edges.truncate(2);
        "zero-capacity closed receiver terminal": c.minima[1].floor_mm = 5;
        "invalid repeated node death": c.minima[1].floor_mm = 6;
        "resolver changed physical witness": c.bend = |b| b.spill.from.x += 1,
            c.bend = |b| b.spill.to = None, c.bend = |b| b.spill.sill = HeightMm::new(99);
        "domain export has modeled target":
            c.bend = |b| b.spill.receiving = ReceivingAccount::DomainExport;
        "spill returns to same component":
            c.bend = |b| b.spill.receiving = ReceivingAccount::Lake(BasinId(2 << 32 | 1));
        "bound terminal extent": c.bend = |b| b.source_terminal.y = 5;
        "spill source outside pre-event component": c.bend = |b| b.source_terminal = place(5, 2);
        "spill target inside pre-event component":
            c.bend = |b| b.target_terminal = Some(b.source_terminal);
        "unresolved receiver owner": c.routing.edit(18, |b| b[8..12].fill(255));
        "terminal authority": c.routing.edit(18, |b| b[8] = 20), c.routing.edit(18, |b| b[0] = 0),
            c.routing.edit(19, |b| b[8] = 17);
        "terminal classification": c.routing.edit(17, |b| b[12] = 4);
        "spill source is not a closed catchment": c.routing.edit(18, |b| b[8] = 7);
        "physical sill": c.edges[0].sill_mm = 6;
    };
    refuses(&pits().before("basins"), Chain::nest, changes);
    let rim = World::draw("9 9 9\n9 0 9\n9 9 9", 0, 0);
    let changes = changes! { c: Chain =>
        "absent spill target is not rim export":
            c.bend = |b| b.spill.receiving = ReceivingAccount::Sea;
    };
    refuses(&rim.before("basins"), Chain::nest, changes);
}
