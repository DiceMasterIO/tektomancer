//! A flat-colour debug view of a scene, for checking the data by eye.
//!
//! Legend:
//! - square fill: normal (cream), difficult (khaki, hatched), wade (light
//!   blue), swim (deep blue), impassable (grey); darker with elevation;
//! - obscurement: light (green tint), heavy (dark grey tint);
//! - cover pips in the square's top-left: one per degree (half, ¾, total);
//! - climb: short red bars on square edges that need climbing;
//! - regions: thin outlines (olive for difficult, blue for water);
//! - vision blockers: green canopy octagons, purple prop polygons;
//! - walls: black wall, cyan window, brown closed / green open door,
//!   orange gate, magenta secret door;
//! - lights: solid yellow bright radius, dashed orange dim radius;
//! - spawn hints: grey dots on open squares, teal rings by entrances, teal
//!   bars along edge exits.

mod draw;

use crate::error::SceneError;
use crate::types::{
    BlockerKind, CoverLevel, Edge, Movement, Obscurement, RegionKind, Scene, Sq, WallKind,
};
use draw::Pen;
use tektomancer_tactical::Rgba;

/// Renders the debug view.
///
/// # Errors
/// `ppsq` outside 8–256, or an image too large.
pub fn scene_debug_image(scene: &Scene, ppsq: u32) -> Result<Rgba, SceneError> {
    if !(8..=256).contains(&ppsq) {
        return Err(SceneError::Options(format!("ppsq {ppsq} is outside 8–256")));
    }
    let side = |squares: u32| squares.checked_mul(ppsq).filter(|v| *v <= 16384);
    let (Some(pw), Some(ph)) = (side(scene.width), side(scene.height)) else {
        return Err(SceneError::Options("image larger than 16384 px".into()));
    };
    let mut img = Rgba::filled(pw, ph, [255, 255, 255, 255]);
    let mut view = View {
        scene,
        pen: Pen(&mut img),
        s: ppsq as f32,
    };
    view.squares();
    view.grid();
    view.regions();
    view.blockers();
    view.walls();
    view.lights();
    view.hints();
    Ok(img)
}

/// A scene being drawn, one layer per method.
struct View<'a> {
    scene: &'a Scene,
    pen: Pen<'a>,
    /// Pixels per square.
    s: f32,
}

impl View<'_> {
    /// The pixel of grid line `v`.
    fn px(&self, v: u32) -> f32 {
        v as f32 * self.s
    }

    /// The width of a fine line.
    fn thin(&self) -> f32 {
        (self.s / 32.0).max(1.0)
    }

    /// The centre of a square, in pixels.
    fn centre(&self, q: Sq) -> (f32, f32) {
        (self.px(q.0) + self.s * 0.5, self.px(q.1) + self.s * 0.5)
    }

    /// Movement, elevation, obscurement, cover and climbs per square.
    fn squares(&mut self) {
        let (scene, s) = (self.scene, self.s);
        for y in 0..scene.height {
            for x in 0..scene.width {
                let i = y as usize * scene.width as usize + x as usize;
                let m = scene.movement.get(i).copied().unwrap_or_default();
                let (x0, y0) = (self.px(x), self.px(y));
                let pen = &mut self.pen;
                let mut wash = |c| pen.rect(x0, y0, x0 + s, y0 + s, c);
                wash(movement_colour(m));
                let e = scene.elevation_ft.get(i).copied().unwrap_or(0);
                // Higher ground darker brown, lower ground bluer: 4 alpha per foot.
                let shade = u8::try_from((i32::from(e).abs() * 4).min(160)).unwrap_or(0);
                let tint = if e >= 0 { [90, 50, 10] } else { [20, 40, 90] };
                wash([tint[0], tint[1], tint[2], shade]);
                if m == Movement::Difficult {
                    hatch(&mut self.pen, x0, y0, s);
                }
                match scene.obscured.get(i) {
                    Some(Obscurement::Light) => {
                        self.pen.rect(x0, y0, x0 + s, y0 + s, [40, 140, 40, 50]);
                    }
                    Some(Obscurement::Heavy) => {
                        self.pen.rect(x0, y0, x0 + s, y0 + s, [30, 30, 30, 120]);
                    }
                    _ => {}
                }
                let pips = match scene.cover.get(i) {
                    Some(CoverLevel::Half) => 1,
                    Some(CoverLevel::ThreeQuarters) => 2,
                    Some(CoverLevel::Total) => 3,
                    _ => 0,
                };
                for p in 0..pips {
                    let o = s * (0.08 + 0.16 * p as f32);
                    self.pen.rect(
                        x0 + o,
                        y0 + s * 0.08,
                        x0 + o + s * 0.12,
                        y0 + s * 0.2,
                        [170, 20, 20, 255],
                    );
                }
                let climb = scene.climb.get(i).copied().unwrap_or(0);
                climb_bars(&mut self.pen, climb, x0, y0, s);
            }
        }
    }

    fn grid(&mut self) {
        let (w, h) = (self.scene.width, self.scene.height);
        let (right, bottom) = (self.px(w), self.px(h));
        for x in (0..=w).map(|x| self.px(x)).collect::<Vec<_>>() {
            self.pen.line((x, 0.0), (x, bottom), 1.0, [0, 0, 0, 40]);
        }
        for y in (0..=h).map(|y| self.px(y)).collect::<Vec<_>>() {
            self.pen.line((0.0, y), (right, y), 1.0, [0, 0, 0, 40]);
        }
    }

    fn regions(&mut self) {
        let t = self.thin() * 1.5;
        for r in &self.scene.regions {
            let c = match r.kind {
                RegionKind::Difficult => [110, 110, 20, 230],
                RegionKind::ShallowWater => [40, 120, 200, 230],
                RegionKind::DeepWater => [10, 40, 120, 230],
            };
            for ring in &r.rings {
                let pts: Vec<(f32, f32)> = ring
                    .iter()
                    .map(|p| (self.px(p[0]), self.px(p[1])))
                    .collect();
                for k in 0..pts.len() {
                    self.pen.line(pts[k], pts[(k + 1) % pts.len()], t, c);
                }
            }
        }
    }

    fn blockers(&mut self) {
        let (s, t) = (self.s, self.thin() * 1.5);
        for b in &self.scene.vision_blockers {
            let pts: Vec<(f32, f32)> = b.polygon.iter().map(|p| (p[0] * s, p[1] * s)).collect();
            let (fill, edge) = match b.kind {
                BlockerKind::Canopy => ([30, 120, 30, 40], [20, 90, 20, 220]),
                BlockerKind::Prop => ([120, 40, 160, 60], [100, 20, 140, 230]),
            };
            self.pen.polygon(&pts, fill, edge, t);
        }
    }

    fn walls(&mut self) {
        let t = self.thin();
        for wall in &self.scene.walls {
            let (c, th) = match (wall.kind, wall.open) {
                (WallKind::Wall, _) => ([20, 20, 20, 255], 4.0),
                (WallKind::Window, _) => ([0, 190, 220, 255], 3.0),
                (WallKind::Door, Some(true)) => ([40, 180, 40, 255], 3.0),
                (WallKind::Door, _) => ([140, 80, 20, 255], 4.0),
                (WallKind::Gate, _) => ([240, 130, 0, 255], 4.0),
                (WallKind::Secret, _) => ([220, 0, 200, 255], 4.0),
            };
            let inset = if wall.kind.opens() {
                self.s * 0.12
            } else {
                0.0
            };
            for pair in wall.points.windows(2) {
                let [a, b] = [pair[0], pair[1]].map(|p| (self.px(p[0]), self.px(p[1])));
                let (a, b) = shrink(a, b, inset);
                self.pen.line(a, b, t * th, c);
            }
        }
    }

    fn lights(&mut self) {
        let (s, t) = (self.s, self.thin());
        for l in &self.scene.lights {
            let c = (l.x * s, l.y * s);
            let radius = |ft: u16| f32::from(ft) / 5.0 * s;
            let (bright, dim) = (radius(l.bright_ft), radius(l.dim_ft));
            self.pen.circle(c, bright, t * 2.0, 0.0, [230, 190, 0, 230]);
            self.pen
                .circle(c, dim, t * 1.5, s * 0.3, [230, 120, 0, 200]);
            self.pen.disc(c, s * 0.12, [230, 170, 0, 255]);
        }
    }

    /// Spawn hints: open squares, entrances and exits.
    fn hints(&mut self) {
        let (s, t) = (self.s, self.thin());
        let hints = &self.scene.spawn_hints;
        for q in &hints.open {
            let c = self.centre(*q);
            self.pen.disc(c, s * 0.06, [90, 90, 90, 200]);
        }
        for q in hints.entrances.iter().flat_map(|e| &e.squares) {
            let c = self.centre(*q);
            self.pen
                .circle(c, s * 0.22, t * 1.5, 0.0, [0, 150, 140, 255]);
        }
        for x in &hints.exits {
            let (mut x0, mut y0) = (self.px(x.from.0), self.px(x.from.1));
            let (mut x1, mut y1) = (self.px(x.to.0) + s, self.px(x.to.1) + s);
            let band = s * 0.15;
            match x.edge {
                Edge::N => y1 = y0 + band,
                Edge::S => y0 = y1 - band,
                Edge::W => x1 = x0 + band,
                Edge::E => x0 = x1 - band,
            }
            self.pen.rect(x0, y0, x1, y1, [0, 150, 140, 150]);
        }
    }
}

/// Renders the debug view as PNG bytes.
///
/// # Errors
/// As [`scene_debug_image`], or PNG encoding failure.
pub fn scene_debug_png(scene: &Scene, ppsq: u32) -> Result<Vec<u8>, SceneError> {
    let mut out = Vec::new();
    scene_debug_image(scene, ppsq)?
        .encode_png(&mut out)
        .map_err(|e| SceneError::Png(e.to_string()))?;
    Ok(out)
}

fn movement_colour(m: Movement) -> [u8; 4] {
    match m {
        Movement::Normal => [236, 230, 212, 255],
        Movement::Difficult => [214, 204, 150, 255],
        Movement::Wade => [160, 205, 235, 255],
        Movement::Swim => [60, 110, 190, 255],
        Movement::Impassable => [120, 115, 110, 255],
    }
}

#[allow(clippy::cast_precision_loss)]
fn hatch(pen: &mut Pen<'_>, x0: f32, y0: f32, s: f32) {
    for k in 1..4 {
        let o = s * k as f32 / 4.0;
        pen.line((x0 + o, y0), (x0, y0 + o), 1.0, [110, 100, 30, 150]);
        pen.line((x0 + s, y0 + o), (x0 + o, y0 + s), 1.0, [110, 100, 30, 150]);
    }
}

fn climb_bars(pen: &mut Pen<'_>, mask: u8, x0: f32, y0: f32, s: f32) {
    let c = [220, 30, 30, 230];
    let (a, b, th) = (s * 0.3, s * 0.7, (s / 16.0).max(1.0));
    let e = s * 0.06;
    for (bit, from, to) in [
        (0, (x0 + a, y0 + e), (x0 + b, y0 + e)),
        (2, (x0 + s - e, y0 + a), (x0 + s - e, y0 + b)),
        (4, (x0 + a, y0 + s - e), (x0 + b, y0 + s - e)),
        (6, (x0 + e, y0 + a), (x0 + e, y0 + b)),
    ] {
        if mask & (1 << bit) != 0 {
            pen.line(from, to, th, c);
        }
    }
}

fn shrink(a: (f32, f32), b: (f32, f32), d: f32) -> ((f32, f32), (f32, f32)) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt().max(1e-6);
    let (ux, uy) = (dx / len * d, dy / len * d);
    ((a.0 + ux, a.1 + uy), (b.0 - ux, b.1 - uy))
}
