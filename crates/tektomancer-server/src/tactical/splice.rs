//! Pasting a client-edited cell into its apron block (1.0 task 04;
//! logic/16 §api-tactical, logic/11 §seam-art).
//!
//! `POST /v1/tactical/bake` renders an edited cell so its edges join the
//! unedited neighbours: the server takes the cell's apron block from the
//! block source, exactly as the cell route does, replaces its centre with
//! the posted layout and renders the apron window cropped to the cell.
//!
//! [`splice`]'s rules, in squares local to the apron, are those of the cut
//! the cell route sends (`tektomancer_blocks::crop`, review 3.6-9), so whatever a
//! client edits in the body it got lands, and an unedited post reproduces
//! the apron exactly:
//!
//! - **Squares** inside the cell come from the post, the rest from the apron.
//! - **Walls** go by their edge: every edge of the cell, its four border
//!   edges included, comes from the post (a wall a client removes from
//!   the cell's border is gone, one it adds stands); other edges from the
//!   apron.
//! - **Placements and lights** go by their position, half-open as the cut:
//!   one on the cell's west or north border line is the cell's, one on its
//!   east or south line the neighbour's. Items anchored in the cell come
//!   from the post, the rest from the apron, so an item straddling the
//!   edge is drawn exactly once.
//! - Posted items the cell does not hold (a wall off its edges, a
//!   placement or light anchored outside it) cannot be baked into this
//!   cell: they are counted in the job's `ignored`, never dropped silently
//!   ([`ignored`]).
//! - **Order** is kept: each apron item in the cell is replaced, in turn,
//!   by the next posted item; spare posted items follow the apron's, and
//!   spare apron slots are dropped. An unedited post therefore reproduces
//!   the apron layout exactly, item order included.
//! - **Name, size and origin** are the apron's.

use super::bake_dto::BakeIgnored;
use crate::error::{ServerError, ServerResult};
use tektomancer_blocks::Cut;
use tektomancer_tactical::TacticalLayout;

/// Keeps `apron`'s items anchored outside the cell and replaces the inside
/// ones with `posted` (already in apron squares), in the documented order.
fn merge<T: Clone>(apron: &[T], posted: Vec<T>, inside: impl Fn(&T) -> bool) -> Vec<T> {
    let mut posted = posted.into_iter();
    let mut out = Vec::with_capacity(apron.len());
    for item in apron {
        if !inside(item) {
            out.push(item.clone());
        } else if let Some(p) = posted.next() {
            out.push(p);
        }
    }
    out.extend(posted);
    out
}

/// The posted items a bake of `cell` cannot place in it: walls off its
/// edges, placements and lights anchored outside it (review 3.6-9).
#[must_use]
pub fn ignored(cell: &TacticalLayout) -> BakeIgnored {
    let local = Cut {
        x: 0,
        y: 0,
        w: cell.width,
        h: cell.height,
    };
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    BakeIgnored {
        walls: count(
            cell.walls
                .iter()
                .filter(|w| local.edge(w.x, w.y, w.axis).is_none())
                .count(),
        ),
        placements: count(
            cell.placements
                .iter()
                .filter(|p| !local.holds(p.x, p.y))
                .count(),
        ),
        lights: count(
            cell.lights
                .iter()
                .filter(|l| !local.holds(l.x, l.y))
                .count(),
        ),
    }
}

/// `apron` with its `cell.width × cell.height` squares at `at` (apron
/// squares) and the edges and items of the cell replaced by `cell`'s.
///
/// # Errors
/// [`ServerError::InvalidLayout`] when `cell` does not fit inside `apron`
/// at `at`, or its square count does not match its size.
pub fn splice(
    apron: &TacticalLayout,
    cell: &TacticalLayout,
    at: (u32, u32),
) -> ServerResult<TacticalLayout> {
    let rect = Cut {
        x: at.0,
        y: at.1,
        w: cell.width,
        h: cell.height,
    };
    let fits = |o: u32, n: u32, max: u32| o.checked_add(n).is_some_and(|e| e <= max);
    if !fits(at.0, cell.width, apron.width) || !fits(at.1, cell.height, apron.height) {
        return Err(ServerError::InvalidLayout(format!(
            "a {}x{} cell at {},{} leaves the {}x{} apron",
            cell.width, cell.height, at.0, at.1, apron.width, apron.height
        )));
    }
    let count = |l: &TacticalLayout| l.width as usize * l.height as usize;
    if cell.squares.len() != count(cell) || apron.squares.len() != count(apron) {
        return Err(ServerError::InvalidLayout(
            "squares do not match the layout size".into(),
        ));
    }
    let mut out = apron.clone();
    let (aw, cw) = (apron.width as usize, cell.width as usize);
    for row in 0..cell.height as usize {
        let dst = (at.1 as usize + row) * aw + at.0 as usize;
        if let (Some(d), Some(s)) = (
            out.squares.get_mut(dst..dst + cw),
            cell.squares.get(row * cw..(row + 1) * cw),
        ) {
            d.clone_from_slice(s);
        }
    }
    let local = Cut { x: 0, y: 0, ..rect };
    #[allow(clippy::cast_precision_loss)] // window offsets are small
    let (dx, dy) = (at.0 as f32, at.1 as f32);
    let walls = cell
        .walls
        .iter()
        .filter(|w| local.edge(w.x, w.y, w.axis).is_some())
        .map(|w| {
            let mut w = w.clone();
            w.x += at.0;
            w.y += at.1;
            w
        })
        .collect();
    out.walls = merge(&apron.walls, walls, |w| {
        rect.edge(w.x, w.y, w.axis).is_some()
    });
    let placements = cell
        .placements
        .iter()
        .filter(|p| local.holds(p.x, p.y))
        .map(|p| {
            let mut p = p.clone();
            p.x += dx;
            p.y += dy;
            p
        })
        .collect();
    out.placements = merge(&apron.placements, placements, |p| rect.holds(p.x, p.y));
    let lights = cell
        .lights
        .iter()
        .filter(|l| local.holds(l.x, l.y))
        .map(|l| {
            let mut l = *l;
            l.x += dx;
            l.y += dy;
            l
        })
        .collect();
    out.lights = merge(&apron.lights, lights, |l| rect.holds(l.x, l.y));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use serde_json::{json, Value};

    fn read<T: DeserializeOwned>(items: Value) -> T {
        serde_json::from_value(items).unwrap()
    }

    fn wall(x: u32, y: u32, axis: &str) -> Value {
        json!({ "x": x, "y": y, "axis": axis, "kind": "run", "kit": "stone" })
    }

    fn prop(id: &str, x: f32, y: f32) -> Value {
        json!({ "asset": { "id": id }, "x": x, "y": y })
    }

    fn light(x: f32, y: f32) -> Value {
        json!({ "x": x, "y": y, "radius_ft": 20, "colour": [255, 200, 120] })
    }

    /// A 10 x 8 apron around a 4 x 4 cell at (3, 2). The items of the two
    /// alternate, and some stand on the cell's border.
    fn apron() -> TacticalLayout {
        let mut l = TacticalLayout::new("apron", 10, 8, "grass");
        for (feet, square) in (0..).zip(&mut l.squares) {
            square.elevation_ft = feet;
        }
        let upright = [(1, 1), (4, 3), (9, 7), (6, 5), (7, 2)];
        l.walls = read(json!(upright.map(|(x, y)| wall(x, y, "vertical"))));
        let (inside, outside) = (prop("in", 3.5, 2.5), prop("out", 0.5, 0.5));
        let (east, west) = (prop("east", 7.0, 3.0), prop("west", 3.0, 4.0));
        l.placements = read(json!([inside, outside, east, west]));
        l.lights = read(json!([light(8.0, 1.0), light(4.25, 4.75)]));
        l.origin = Some([100, 200]);
        l
    }

    fn cell((x, y): (u32, u32)) -> TacticalLayout {
        let (w, h) = (4, 4);
        tektomancer_blocks::crop::layout(&apron(), Cut { x, y, w, h }, "cell")
    }

    #[test]
    fn an_unedited_cell_changes_nothing() {
        for at in [(3, 2), (0, 0), (6, 4), (2, 1)] {
            assert_eq!(splice(&apron(), &cell(at), at).unwrap(), apron());
        }
        assert_eq!(ignored(&cell((3, 2))), BakeIgnored::default());
    }

    /// The cell's west and north border lines are its own, the others its
    /// neighbours'; a border wall is always the cell's.
    #[test]
    fn an_edit_lands_in_its_place_once() {
        let mut edited = cell((3, 2));
        edited.squares[2 * 4 + 1].ground = "water".into();
        edited.walls.retain(|w| (w.x, w.y) != (4, 0));
        edited.walls.push(read(wall(2, 4, "horizontal")));
        edited.placements.remove(0);
        edited.placements.push(read(prop("tree", 0.0, 2.0)));
        edited.lights.clear();
        let mut expected = apron();
        expected.squares[4 * 10 + 4].ground = "water".into();
        expected.walls[4] = read(wall(5, 6, "horizontal"));
        expected.placements[0] = read(prop("west", 3.0, 4.0));
        expected.placements[3] = read(prop("tree", 3.0, 4.0));
        expected.lights.pop();
        // What the cell cannot hold is counted, and stays out.
        edited.walls.push(read(wall(5, 0, "vertical")));
        let beside = json!([prop("east", 4.0, 1.0), prop("south", 1.0, 4.0)]);
        edited.placements.append(&mut read(beside));
        let beside = json!([light(-0.1, 1.0), light(1.0, 9.0), light(4.0, 0.0)]);
        edited.lights.append(&mut read(beside));
        assert_eq!(splice(&apron(), &edited, (3, 2)).unwrap(), expected);
        let counts = json!({ "walls": 1, "placements": 2, "lights": 3 });
        assert_eq!(json!(ignored(&edited)), counts);
    }

    #[test]
    fn cells_that_do_not_fit_are_refused() {
        let (corner, mut short) = (cell((0, 0)), cell((0, 0)));
        short.squares.pop();
        for (cell, at) in [(&corner, (7, 0)), (&corner, (0, 5)), (&short, (0, 0))] {
            let refused = splice(&apron(), cell, at).unwrap_err();
            assert_eq!(refused.body().error.code, "invalid_layout", "{at:?}");
        }
    }
}
