//! Hierarchical subdivision of one land block into fields.
//!
//! A region is split across its long axis (or along the contour on a
//! slope, or lengthwise into long narrow closes) at a jittered position,
//! with a slight kink in old enclosure, until it reaches the field size
//! its ground asks for ([`Context::target_sq`]). Where a road crosses a
//! region that is still to be split, the road itself is the cut, so fields
//! line the roads; where land use changes within a region, the cut that
//! best separates it wins, so woods and meadows keep field-edge outlines.
//! Every cut ends on its parent's boundary: junctions are T-shaped.
//! A cut must meet that boundary at [`MIN_CORNER_DEG`] or more, so no
//! field gets a sharp wedge corner; where every cut would, the region
//! stays whole and the sliver remains part of its neighbour. Only a road
//! may force a sharper corner, and only where the road itself runs.

use super::candidate::Candidate;
use super::context::{ancient_at, leaf_use, Context, Ground};
use super::cut::Cut;
use super::guide::Guide;
use super::lattice::{outline, BlockId};
use super::poly::{extent, major_axis, moments, perp, Moments, P};
use super::Site;
use crate::fields::FieldKind;
use crate::geom::{h3, u01};

/// Smallest field, squares (0.16 ha).
pub const MIN_AREA: f64 = 640.0;
/// Narrowest field across, squares (19 m).
pub(super) const MIN_WIDTH: f64 = 12.0;
/// Longest field, squares (280 m).
pub const MAX_LEN: f64 = 180.0;
/// Regions of mixed land use split down to this size, squares (1.2 ha).
const MIXED_STOP: f64 = 4_800.0;
/// Least share of its principal-axis box a field fills (a right triangle
/// fills a half, a rectangle all of it).
const MIN_FILL: f64 = 0.64;
/// Deepest split.
const MAX_DEPTH: u32 = 24;
/// Least angle, degrees, at which a cut may meet its region's boundary:
/// sharper corners make wedge-shaped fields. A little above the 35° the
/// shape tests hold every field to, for the warp and the rasterisation.
pub const MIN_CORNER_DEG: f64 = 38.0;

/// A node of a block's tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// An inner node: its cut and the children on its right (`0`) and
    /// left-normal (`1`) sides.
    Split {
        /// The cut.
        cut: Cut,
        /// Child node indices.
        kids: [u32; 2],
    },
    /// A field: index into the block's sites.
    Leaf(u32),
}

/// One block's field tree.
#[derive(Debug, Clone)]
pub struct Tree {
    /// Its outline (warped squares).
    pub outline: Vec<P>,
    /// Nodes; the root is node 0.
    pub nodes: Vec<Node>,
}

/// Splits one block.
pub(super) struct Builder<'a, 'g> {
    pub seed: u64,
    g: &'a Ground<'g>,
    /// The roads that may cut the block.
    pub guides: &'a [Guide],
    id: BlockId,
    /// The local origin moments are taken about.
    pub origin: P,
    /// The block's outline, closed.
    pub rim: Vec<P>,
    nodes: Vec<Node>,
    sites: Vec<Site>,
    /// The cuts above the node being split, root first.
    pub above: Vec<Cut>,
}

/// Builds the field tree of block `id` and its fields.
#[must_use]
pub fn build(seed: u64, g: &Ground<'_>, guides: &[Guide], id: BlockId) -> (Tree, Vec<Site>) {
    let poly = outline(seed, id);
    let mut b = Builder {
        seed,
        g,
        guides,
        id,
        origin: poly[0],
        rim: poly.iter().chain(poly.first()).copied().collect(),
        nodes: Vec::new(),
        sites: Vec::new(),
        above: Vec::new(),
    };
    b.node(std::slice::from_ref(&poly), 1, 0);
    (
        Tree {
            outline: poly,
            nodes: b.nodes,
        },
        b.sites,
    )
}

/// A hash-drawn value in `[0, 1)` for decision `k` of a node.
pub(super) fn draw(h: u64, k: u64) -> f64 {
    u01(h ^ k.wrapping_mul(0x9E37_79B9_7F4A_7C15))
}

impl Builder<'_, '_> {
    fn node(&mut self, region: &[Vec<P>], path: u32, depth: u32) -> u32 {
        let me = u32::try_from(self.nodes.len()).unwrap_or(u32::MAX);
        self.nodes.push(Node::Leaf(0));
        let mo = moments(region, self.origin);
        let mut ctx = Context::new(self.g, region, mo.centroid, mo.area);
        ctx.ancient = ancient_at(self.seed, mo.centroid, self.g.style);
        let h = h3(self.seed, 0x5D17, self.id.0, self.id.1, i64::from(path));
        let e1 = major_axis(mo.cov);
        let (lo, hi) = extent(region, e1);
        let l1 = hi - lo;
        let (lo2, hi2) = extent(region, perp(e1));
        let l2 = hi2 - lo2;
        // Field sizes vary about the target: 0.4× to 2.2×.
        let jitter = tektomancer_ids::pmath::exp(
            tektomancer_ids::pmath::ln(0.4) + draw(h, 1) * tektomancer_ids::pmath::ln(2.2 / 0.4),
        );
        let target = ctx.target_sq(self.g.style) * jitter;
        let fits =
            mo.area <= target && l1 <= MAX_LEN && (ctx.purity >= 0.8 || mo.area <= MIXED_STOP);
        let small = mo.area < 2.4 * MIN_AREA;
        if !(fits || small || depth >= MAX_DEPTH) {
            for cand in self.candidates(region, &mo, &ctx, h, (e1, l1, l2), target) {
                let kids = cand.children(region);
                if !self.valid(region, &kids, &cand) {
                    continue;
                }
                let [right, left] = kids;
                self.above.push(cand.cut.clone());
                let a = self.node(&right, path * 2, depth + 1);
                let b = self.node(&left, path * 2 + 1, depth + 1);
                self.above.pop();
                self.nodes[me as usize] = Node::Split {
                    cut: cand.cut,
                    kids: [a, b],
                };
                return me;
            }
        }
        let leaf = self.leaf(&mo, &ctx, path, h, (e1, l2));
        self.nodes[me as usize] = Node::Leaf(leaf);
        me
    }

    /// Both children are large and wide enough, and no corner the cut
    /// makes is a wedge (unless the cut is a road).
    fn valid(&self, region: &[Vec<P>], kids: &[Vec<Vec<P>>; 2], cand: &Candidate) -> bool {
        let n = perp(cand.line.1);
        let sized = kids.iter().all(|k| {
            let (lo, hi) = extent(k, n);
            let m = moments(k, self.origin);
            m.area >= MIN_AREA && hi - lo >= MIN_WIDTH && (!cand.strict || fill(k, &m) >= MIN_FILL)
        });
        if !sized {
            return false;
        }
        // A road meets the boundary as it must; where it ends inside the
        // region the cut runs on as a straight ray, which must not.
        let pts = cand.cut.points();
        let angle = if cand.road {
            let n = pts.len();
            self.corner_deg(region, &pts[..2], false)
                .min(self.corner_deg(region, &pts[n - 2..], false))
        } else {
            self.corner_deg(region, pts, true)
        };
        angle >= MIN_CORNER_DEG
    }

    fn leaf(&mut self, mo: &Moments, ctx: &Context, path: u32, h: u64, axes: (P, f64)) -> u32 {
        let (e1, l2) = axes;
        let key = (self.id.0, self.id.1, path);
        let hkey = Site::hash_key(key);
        let (kind, crop) = leaf_use(ctx, mo.centroid, self.g, self.seed, hkey);
        // Strips run down the slope where there is one (so the furrows
        // drain), else along the furlong, sometimes across it.
        let along = if kind != FieldKind::Strips {
            e1
        } else if ctx.slope > 0.04 && draw(h, 10) < 0.7 {
            ctx.grad
        } else if l2 >= 90.0 && draw(h, 11) < 0.3 {
            perp(e1)
        } else {
            e1
        };
        self.sites.push(Site {
            key,
            p: mo.centroid,
            class: ctx.class,
            along,
            slope: ctx.slope,
            kind,
            crop,
            area: mo.area,
        });
        u32::try_from(self.sites.len() - 1).unwrap_or(u32::MAX)
    }
}

/// The share of its principal-axis bounding box a region fills.
fn fill(region: &[Vec<P>], m: &Moments) -> f64 {
    let e1 = major_axis(m.cov);
    let (a, b) = extent(region, e1);
    let (c, d) = extent(region, perp(e1));
    m.area / ((b - a) * (d - c)).max(1e-9)
}
