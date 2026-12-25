//! What the annual stages and the fine flow refuse: basins, cells, transfers
//! and rows that do not describe one physical tree of water.
use super::*;
use crate::hydrology::annual::AnnualDestination;
use crate::hydrology::extraction::CellEnd;
use crate::hydrology::saddles::Node;
use tektomancer_core::hydrology::{JunctionId, ReachId, ReceivingAccount};
use tektomancer_core::DischargeMilli;

/// The pits so dry that no lake passes the shelf at 11 mm.
fn arid() -> World {
    World::draw(PITS, 100, 20_000)
}
/// The pits so wet that one lake fills the bowl and feeds a channel.
fn wet() -> World {
    World::draw(PITS, 16_000, 9)
}

/// Rows 0 to 2 are the pits at 1, 2 and 3 mm, row 3 joins the first two at 5
/// and row 4 joins it to the third at 10.
#[test]
fn the_topology_checks_basins_and_saddles() {
    let changes = changes! { c: Chain =>
        "resource limit": c.caps.topology.leaves = 6, c.caps.topology.nodes = 6,
            (c.caps.topology.leaves, c.caps.topology.nodes) = (41, 41);
        "child count": c.children.resize(6, BasinId(9));
        "node count/order": c.basins.swap(0, 1), c.basins[1] = c.basins[0].clone(),
            c.caps.topology.nodes = 4;
        "child span": c.basins[4].children.count = 3, c.basins[0].children.offset = 1,
            c.basins[3].children.count = 1;
        "missing physical spill": c.basins[0].spill = None;
        "node identity/anchor": c.basins[0].anchor.x = 8, c.basins[0].anchor.x = 2,
            c.basins[0].id.0 -= 1, c.basins[3].id.0 = c.basins[2].id.0 + 1;
        "unknown junction breakpoint": c.basins[4].spill.as_mut().unwrap().receiving =
            ReceivingAccount::Junction(JunctionId(9));
        "final reach in potential spill authority": c.basins[4].spill.as_mut().unwrap().receiving =
            ReceivingAccount::Reach(ReachId(9));
        "missing rows": c.basins.truncate(4);
        "unknown physical basin": c.basins[0].parent = Some(BasinId(1)),
            c.edges[0].left = Node::Closed(c.edges[0].from);
        "child order/overlap": c.children.swap(0, 1), c.basins[4].children.offset = 1;
        "child relation": c.children[1] = c.basins[2].id, c.basins[1].parent = c.basins[2].parent;
        "unequal child sills": c.basins[1].spill.as_mut().unwrap().sill = HeightMm::new(6);
        "internal floor": c.basins[3].floor = HeightMm::new(0);
        "leaf count": c.caps.topology.leaves = 4;
        "unowned child slot": c.children.push(c.children[0]);
        "retained capacity/parent": c.basins[4].spill = c.basins[3].spill,
            c.basins[2].floor = HeightMm::new(11);
        "nonleaf destination": c.basins[4].spill.as_mut().unwrap().receiving =
            ReceivingAccount::Lake(c.basins[3].id);
        "edge count/codec": c.edges.push(c.edges[0]), c.edges[0].to = None;
        "accepted edge order": c.edges.swap(0, 1), c.edges[1] = c.edges[0];
        "exterior edge below root spill": c.edges[2].sill_mm = 11;
        "edge internal below sill": c.edges[1] = Saddle { sill_mm: 6, ..c.edges[0] };
        "join sill": c.edges[0].sill_mm = 4;
        "missing accepted edges": c.edges.truncate(2);
        "incomplete join tree":
            c.edges = vec![c.edges[1], c.edges[2], Saddle { sill_mm: 13, ..c.edges[2] }];
    };
    refuses(&arid().before("topology"), Chain::adapt, changes);
}

#[test]
fn the_sums_check_nodes_and_cells() {
    let changes = changes! { c: Chain =>
        "node order": c.nodes.swap(0, 1), c.nodes[1].id = c.nodes[0].id;
        "node shape or populated input": c.nodes[0].spill = None,
            c.nodes[0].spill.as_mut().unwrap().sill = HeightMm::new(1),
            c.nodes[0].local_runoff = Litres(1), c.nodes[0].local_precipitation = Litres(1),
            c.nodes[0].local_land_loss = Litres(1), c.nodes[0].bands = 0..1,
            c.nodes[3].children.start = 9, c.nodes[0].bands.start = 1,
            c.nodes[0].floor = HeightMm::new(0);
        "missing parent": c.nodes[0].parent = Some(BasinId(1));
        "parent event": c.nodes[3].parent = Some(c.nodes[3].id),
            c.nodes[4].floor = HeightMm::new(4), c.nodes[4].birth = HeightMm::new(11),
            c.nodes[0].parent = c.nodes[2].parent;
        "child count": c.nodes[3].children.end = 1, c.nodes[4].children.end = 3,
            (c.nodes[1].parent, c.nodes[3].children.end) = (None, 1);
        "cell order or coverage": c.cells.swap(3, 4), c.cells[8].at.y = 0;
        "too many cells": c.cells.push(c.cells[0].clone());
        "positive marine bed": c.cells[7].bed = HeightMm::new(1);
        "unknown owner": c.cells[0].terminal = Terminal::Basin(BasinId(1));
        "nonleaf owner or bed below floor": c.cells[17].bed = HeightMm::new(0),
            c.cells[0].terminal = Terminal::Basin(c.nodes[3].id);
        "incomplete domain": c.cells.truncate(39);
    };
    let c = arid().before("bands");
    refuses(&c, Chain::sum, changes);
    // Nothing can be made of a sum that failed once.
    let mut sums = summing::Aggregator::new(c.world.extent, c.nodes, c.caps.sums).unwrap();
    assert!(sums.push(&c.cells[1]).is_err());
    assert!(refusal(sums.push(&c.cells[0])).ends_with("failed accumulator"));
    assert!(refusal(sums.finish()).ends_with("failed accumulator"));
}

#[test]
fn the_annual_solve_checks_its_input() {
    let changes = changes! { c: Chain =>
        "too many child/join entries": c.children.resize(6, BasinId(9)),
            c.joins.resize(6, c.joins[0]);
        "node identity order": c.nodes.swap(0, 1), c.nodes[1].id = c.nodes[0].id;
        "node spans": c.nodes[3].children.start = 3, c.nodes[4].children.end = 5,
            c.nodes[0].bands.end = 0, c.nodes[4].bands.end += 1;
        "missing physical exit": c.nodes[2].spill = None;
        "nonpositive retained capacity": c.nodes[3].floor = HeightMm::new(6),
            c.nodes[3].spill = c.nodes[0].spill;
        "parent sill": c.nodes[3].birth = HeightMm::new(6);
        "unknown basin": c.nodes[0].parent = Some(BasinId(1)), c.bands[0].owner = BasinId(1),
            c.joins[0].parent = BasinId(1);
        "root destination": c.nodes[4].destination = None;
        "R=P-A": c.nodes[0].local_runoff.0 += 1, c.nodes[0].local_land_loss.0 = 1 << 40;
        "internal source":
            (c.nodes[3].local_precipitation, c.nodes[3].local_runoff) = (Litres(1), Litres(1)),
            (c.nodes[3].local_precipitation, c.nodes[3].local_land_loss) = (Litres(1), Litres(1));
        "leaf floor": c.nodes[0].floor = HeightMm::new(0);
        "overlapping child span": c.nodes[4].children.start = 1;
        "child relation": c.children[1] = c.children[0],
            (c.nodes[1].parent, c.nodes[1].spill) = (c.nodes[2].parent, c.nodes[2].spill);
        "contracted join/floor": c.nodes[3].floor = HeightMm::new(0), c.nodes[3].children.end = 1;
        "overlapping band span": c.nodes[1].bands.start = 0;
        "band geometry/order": c.bands[0].cells = 0, c.bands[0].bed = HeightMm::new(0),
            c.bands[0].bed = HeightMm::new(5), c.bands.swap(4, 5);
        "duplicate band owner/height": c.bands[6].owner = c.bands[5].owner;
        "band nonleaf owner": c.bands[0].owner = c.nodes[3].id;
        "band P/A/E": c.bands[0].precipitation = Litres(0),
            c.bands[0].open_water_evaporation = Litres(0);
        "missing birth band": c.bands[0].bed = HeightMm::new(2);
        "annual forcing bound": c.bands[0].open_water_evaporation = Litres(1 << 62),
            (c.nodes[0].local_precipitation, c.nodes[0].local_land_loss, c.nodes[0].local_runoff) =
                (Litres((1 << 62) + 1), Litres(0), Litres((1 << 62) + 1));
        "unowned input row": c.children.push(c.children[0]), c.bands.push(c.bands[0].clone());
        "band exceeds owner source": c.bands[0].precipitation.0 = 1 << 40;
        "band outside owner subtree": c.bands[0].owner = c.nodes[1].id;
        "duplicate witness": c.joins[1].witness = c.joins[0].witness;
        "join endpoint membership": c.joins[0].right_child = c.joins[0].left_child,
            c.joins[0].left_child = c.nodes[2].id, c.joins[0].right_child = c.nodes[2].id,
            c.joins[1].left_leaf = c.nodes[3].id, c.joins[1].right_leaf = c.nodes[3].id,
            c.joins[0].left_leaf = c.nodes[2].id, c.joins[0].right_leaf = c.nodes[2].id;
        "join cycle": c.joins.push(AnnualJoin { witness: 9, ..c.joins[0] });
        "incomplete join tree": c.joins.truncate(1);
        "root destination cycle":
            c.nodes[4].destination = Some(AnnualDestination::Basin(c.nodes[0].id));
        "nonleaf receiving terminal":
            c.nodes[4].destination = Some(AnnualDestination::Basin(c.nodes[3].id));
    };
    let mut c = arid().before("nets");
    refuses(&c, Chain::fill, changes);
    // The most rain and evaporation there may be, to the litre.
    let rain: u128 = c.nodes.iter().map(|n| n.local_precipitation.0).sum();
    c.nodes[0].local_precipitation.0 += annual::MAX_ANNUAL - rain;
    c.nodes[0].local_runoff.0 += annual::MAX_ANNUAL - rain;
    let bands = c.bands.iter().map(|b| b.open_water_evaporation.0);
    let evaporation: u128 = bands.sum();
    c.bands[0].open_water_evaporation.0 += annual::MAX_ANNUAL - evaporation;
    c.fill().unwrap();
    // One litre more than a pit costs fills it to the rim and leaves.
    let mut c = World::draw("9 9 9\n9 0 9\n9 9 9", 120, 50_000).before("nets");
    c.nodes[0].local_precipitation.0 += 1;
    c.nodes[0].local_runoff.0 += 1;
    c.fill().unwrap();
    let (lake, left) = (&c.annual.lakes[0], c.annual.balance.domain_outflow);
    assert_eq!((lake.surface.raw(), left), (9, Litres(1)));
}

/// Lakes stand at the sills 5, 10 and 12 between the pits, whose nets of 7, 3
/// and -2 l pass 7, 10 and 8 l on.
#[test]
fn transfers_check_the_tree_and_its_lakes() {
    let mut c = arid().before("transfers");
    for (net, (litres, sill)) in c.nets.iter_mut().zip([(7, 5), (3, 10), (-2, 12)]) {
        (net.net_litres, net.lake) = (litres, Some(net.leaf));
        net.surface = Some(HeightMm::new(sill));
    }
    let changes = changes! { c: Chain =>
        "tree edge count": c.edges.truncate(2);
        "leaf identity/order/state": c.nets.swap(0, 1), c.nets[1] = c.nets[0],
            c.nets[0].lake = None, c.nets[0].surface = None, c.nets[2].leaf.0 += 3;
        "arithmetic overflow": c.nets[0].net_litres = i128::MAX, c.nets[0].net_litres = i128::MIN;
        "spill geometry": c.edges[0].to = None;
        "missing physical leaf": c.nets[0].leaf.0 -= 1;
        "cycle or duplicate edge": c.edges[0] = c.edges[1];
        "disconnected tree": c.edges[2] = Saddle { sill_mm: 9, ..c.edges[1] };
        "disconnected shared lake identity": c.nets[0].lake = c.nets[1].lake,
            (c.nets[2].lake, c.nets[2].surface) = (c.nets[1].lake, c.nets[1].surface);
        "different lake identities submerge shared sill": c.nets[0].surface = c.nets[1].surface;
        "unfunded exterior import": c.nets[2].net_litres = -11;
        "unsupported source spill": c.nets[2].surface = Some(HeightMm::new(11)),
            (c.nets[2].lake, c.nets[2].surface) = (None, None);
    };
    refuses(&c, Chain::normalize, changes);
}

#[test]
fn lake_records_check_the_solution() {
    let changes = changes! { c: Chain =>
        "canonical identity order": c.nodes.swap(0, 1), c.annual.leaf_net.swap(0, 1),
            c.annual.lakes.push(c.annual.lakes[0].clone()), c.nodes[1].id = c.nodes[0].id,
            c.annual.leaf_net[1].leaf = c.annual.leaf_net[0].leaf;
        "missing lake node": c.annual.lakes[0].basin = BasinId(9);
        "nonpositive lake geometry": c.annual.lakes[0].submerged_cells = 0,
            c.annual.lakes[0].surface = HeightMm::new(1);
        "zero transfer row": c.moved[0].annual_volume = Litres(0);
        "missing source leaf": c.moved[0].from_leaf = BasinId(9);
        "dry source spills": c.annual.leaf_net[2].lake = None;
        "missing emitting lake": c.annual.leaf_net[2].lake = Some(BasinId(9));
        "unsupported source spill": c.moved[0].sill = HeightMm::new(11), c.moved[0].from.x = 8;
        "spill adjacency": c.moved[0].to = Some(place(7, 2));
        "target domain": (c.moved[0].from, c.moved[0].to) = (place(7, 2), Some(place(8, 2)));
        "unset target owner": c.routing.edit(22, |b| b[8..12].fill(255));
        "receiving lake surface or internal transfer": c.moved[0].to = Some(place(4, 2));
        "receiving wet identity and surface":
            (c.moved[0].to, c.annual.leaf_net[1].surface) = (Some(place(4, 2)), None);
        "missing receiving lake":
            (c.moved[0].to, c.annual.leaf_net[1].lake) = (Some(place(4, 2)), Some(BasinId(9)));
        "interior domain export": c.moved[0].to = None;
    };
    refuses(&wet().before("lakes"), Chain::record, changes);
}

#[test]
fn the_fine_flow_checks_sources_and_saddles() {
    let changes = changes! { c: Chain =>
        "resource limit": c.caps.flow.absolute_litres += 1, c.caps.flow.absolute_litres = 1,
            c.sources[0].precipitation = Litres(1 << 100);
        "source order/count": c.sources[3].at = c.sources[4].at;
        "unresolved source receiver": c.routing.edit(3, |b| b[12] = 255);
        "unresolved source owner": c.routing.edit(3, |b| b[8..12].fill(255));
        "marine source": c.sources[7].precipitation = Litres(1), c.sources[7].land_loss = Litres(1),
            c.sources[7].evaporation = Litres(1), c.sources[7].marginal = Litres(1),
            c.sources[7].wet = c.sources[17].wet;
        "terminal owner": c.routing.edit(17, |b| b[8] = 19);
        "land loss exceeds precipitation": c.sources[0].land_loss = Litres(1 << 40);
        "nonterminal marginal debit": c.sources[16].marginal = Litres(1);
        "nonpositive wet depth": c.sources[17].wet.as_mut().unwrap().1 = 1;
        "missing source/terminal count": c.caps.flow.accepted_edges = 2;
        "saddle count/codec": c.edges.push(c.edges[2]), c.edges[0].to = None;
        "saddle order": c.edges.swap(0, 1), c.edges[1] = c.edges[0];
        "saddle source ownership": c.edges[0].left = Node::Closed(cell(1));
        "saddle physical sill": c.edges[0].sill_mm = 6;
        "saddle target ownership": c.edges[0].right = Node::Closed(cell(21));
        "saddle open target": c.edges[0].right = Node::Exterior;
        "missing saddles": c.edges.truncate(2);
        "external import": c.sources[17].evaporation.0 = 1 << 60;
    };
    refuses(&wet().before("flow"), Chain::pass, changes);
    let changes = changes! { c: Chain =>
        "direct source ledger": c.direct[0].runoff.0 -= 1, c.direct[1].land_loss.0 += 1;
        "annual/fine export disagreement": c.annual.balance.domain_outflow.0 += 1;
        "whole-domain ledger": c.annual.balance.land_precipitation.0 += 1,
            c.annual.balance.lake_evaporation.0 += 1;
        "arithmetic overflow": c.annual.balance.sea_outflow.0 = u128::MAX;
    };
    refuses(&wet().before("balance"), Chain::close, changes);
}

/// The outlet at cell 22 is dry, 12 mm high, with the sea at 23 and an accepted
/// saddle from the lake cell 13 to its north-west.
#[test]
fn the_metrics_check_lakes_rows_and_edges() {
    let changes = changes! { c: Chain =>
        "extent mismatch": c.flow.extent = Extent::new(5, 8).unwrap();
        "lake table": c.lakes.push(c.lakes[0].clone()), c.lakes[0].submerged_cells = 0,
            c.lakes[0].surface = c.lakes[0].deepest_bed;
        "unknown wet lake": c.lakes.clear(), c.lakes[0].basin = BasinId(9);
        "metrics scratch is not fresh": c.flow.rows[0].metrics.order = 1;
        "marine metric source": c.flow.rows[7].metrics.scalar_annual = 1,
            c.flow.rows[7].lake = c.flow.rows[17].lake;
        "unfinished fine flow": c.flow.rows[0].visited = false;
        "wet surface or source": c.flow.rows[17].metrics.scalar_annual = 1,
            c.flow.rows[17].surface_mm = 13, c.lakes[0].surface = HeightMm::new(13);
        "lake membership count": c.lakes[0].submerged_cells += 1;
        "missing original owner": c.routing.edit(0, |b| b[8..12].fill(255));
        "original owner is not terminal": c.routing.edit(0, |b| b[8] = 1);
        "arithmetic overflow": c.flow.rows[22].net = 1 << 70;
        "unset receiver": c.routing.edit(0, |b| b[12] = 255);
        "interior export": c.flow.rows[17].exterior = true;
        "selected outside direction": c.flow.rows[0].selected = 1;
        "duplicate sea edge": c.flow.rows[22].selected |= 1 << 4, c.flow.rows[22].selected |= 1 << 2;
        "asymmetric saddle": c.flow.rows[22].selected = 0, c.flow.rows[13].selected = 0;
        "duplicate tree edge": (c.flow.rows[20].selected, c.flow.rows[19].selected) =
            (c.flow.rows[20].selected | 1 << 3, c.flow.rows[19].selected | 1 << 4);
        "tree parent authority": c.flow.rows[13].parent = None,
            c.flow.rows[22].parent = Some(cell(13));
        "unwitnessed parent edge": c.flow.rows[22].parent = Some(cell(21));
        "external water import": c.flow.rows[22].net = -1;
        "exterior parent authority": c.flow.rows[22].parent = Some(cell(0));
    };
    refuses(&wet().before("metrics"), Chain::measure, changes);
}

#[test]
fn a_reach_needs_finished_metrics() {
    let changes = changes! { c: Chain =>
        "extent": c.flow.extent = Extent::new(5, 8).unwrap();
        "unfinished fine flow": c.flow.rows[0].visited = false;
        "missing immutable owner": c.routing.edit(22, |b| b[8..12].fill(255));
        "missing final drainage metrics": c.flow.rows[22].metrics.drainage_cells = 0;
        "initiated cell lacks final metrics": c.flow.rows[22].metrics.order = 0;
        "cell scalar differs from greatest outgoing annual flow":
            c.flow.rows[22].metrics.scalar_annual += 1;
        "disconnected lake identity": c.flow.rows[13].surface_mm = 13;
    };
    refuses(&wet().before("reaches"), Chain::save, changes);
}

/// Cell 3,1 feeds the lakes at 1,1 and 4,1: its western branch is no channel by
/// itself, but is saved with the other up to the next cell, where one begins.
/// Two trickles make one at the pit 7,1, which has no edge to draw it on.
#[test]
fn dry_splits_and_dry_ends_are_saved() {
    let map = "20 20 20 20 20 20 20 20 20
        10 0 5 5 0 10 10 0 10
        20 20 20 20 20 20 20 20 20";
    let mut c = World::draw(map, 0, 0).before("flow");
    let litres = |per_second: u128| Litres(per_second * 31_536_000);
    for (i, supply) in [(3, 103), (11, 2), (7, 20), (25, 20)] {
        c.sources[i].precipitation = litres(supply);
    }
    c.sources[16].marginal = litres(40);
    for (i, level, loss) in [(10, 4, 40), (13, 5, 65)] {
        let basin = BasinId(c.world.extent.anchor_key(cell(i)));
        let source = &mut c.sources[i as usize];
        (source.wet, source.evaporation) = (Some((basin, level)), litres(loss));
        c.lakes.push(GlobalLake {
            basin,
            surface: HeightMm::new(level),
            deepest_bed: HeightMm::new(0),
            submerged_cells: 1,
            outlet: None,
            annual_outflow: Litres(0),
            mean_outflow: DischargeMilli::new(0),
        });
    }
    c.pass().unwrap();
    c.measure().unwrap();
    c.save().unwrap();
    let reach = |r: &GlobalReach| (r.from.x, r.to.x, r.mean_discharge.raw());
    let reaches: Vec<_> = c.reaches.iter().map(reach).collect();
    let expected = [(3, 3, 103), (2, 1, 40), (3, 2, 38), (3, 4, 65), (7, 7, 40)];
    assert_eq!((&reaches[..], c.channels.len()), (&expected[..], 3));
    let (at, branches) = (place(3, 1), 2);
    let split = CellEnd::Junction { at, branches };
    let ends: Vec<_> = c.owned.iter().map(|o| o.end).collect();
    assert_eq!(ends, [split, CellEnd::Lake, CellEnd::Lake, CellEnd::Basin]);
    // Forty litres a second are enough for a channel's order and height.
    let of = |i: usize| c.flow.rows[i].metrics;
    assert_eq!([of(10).order, of(11).order], [1, 1]);
    assert_eq!(of(11).hand_at, Some(cell(11)));
}
