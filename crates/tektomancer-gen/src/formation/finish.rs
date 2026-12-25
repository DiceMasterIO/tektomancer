//! Recipe-6 finishing stages after the level loop (logic/02
//! §fine-formation coast, terraces, bathymetry, littoral, canyons, flats,
//! shore classes and §world-water): the coast, then water, the drainage
//! guarantees, and the shore survey last so it describes the published
//! surface.

use super::lattice::{alloc, at_nodes, Lattice};
use super::macro_view::MacroView;
use super::{
    arid, bathymetry, canyon, coast, coastal, flats, flow, glacial, grading, in_discs, littoral,
    margin, plains, sampled, shore, surface, terrace, water, FormationError, Formed, Recipe,
    SinkTest, LOWSTAND_MM, PREPARED_SPACING_UM, SINK_RADIUS_UM, TROUGH_SINK_RADIUS_UM,
};

/// What the macro stages hand the recipe-6 finish.
pub(super) struct Context<'a> {
    pub view: &'a MacroView<'a>,
    pub base_seed: u64,
    /// Endorheic sink points (µm) of the macro basins.
    pub basins: &'a [(i64, i64)],
    pub is_basin: SinkTest<'a>,
    pub shelf: &'a bathymetry::Shelf,
    pub volcanoes: &'a [margin::Volcano],
    pub landforms: Vec<tektomancer_core::Landform>,
    /// Arid endorheic basins (recipe 7; empty before).
    pub arid: &'a [arid::AridBasin],
    /// Recipe 8: alluvial valley floors.
    pub plains: bool,
}

/// Finishes the formed lattice `g` (logic/02 §fine-formation, recipe 6).
///
/// # Errors
/// Allocation failure.
pub(super) fn run(mut g: Lattice, ctx: Context<'_>) -> Result<Formed, FormationError> {
    let Context {
        view,
        base_seed,
        is_basin,
        arid: arid_basins,
        ..
    } = ctx;
    let v9 = view.recipe >= Recipe::V9;
    let mut drains = Drains {
        base_seed,
        v9,
        fills: 0,
    };
    let relief_q8 = lowlands(&mut g, &ctx)?;
    let littoral = coastline(&mut g, &ctx)?;
    // logic/02 §fine-formation flats: fill flats (sediment-filled basins,
    // estuarine infill) are regraded as cost-weighted geodesics, so rivers
    // wander across them instead of running along grid geodesics.
    drains.fine(&mut g, is_basin)?;
    drains.regrade(&mut g, is_basin, 0xF1A7_5000)?;
    // logic/02 §world-water deltas: the one delta rule. River-led,
    // volume-limited lobes, split into delta islands on large rivers. Built
    // after the shore rework and the littoral headland retreat, which would
    // otherwise smooth the lobes away or cut them back into cliffs.
    let mut features = water::WaterFeatures::default();
    // logic/02 §fine-formation climate runoff (recipe 7): channels are
    // sized from runoff-weighted area.
    let runoff = match view.water {
        Some(_) => Some(arid::weights(view, g.width, g.height, g.spacing_um)?),
        None => None,
    };
    // The macro surface is sampled again here rather than held through the
    // littoral stages, to keep the peak allocation down.
    let macro_fine = view.heights_on(&g)?;
    water::delta::build(
        &mut g,
        &macro_fine,
        &relief_q8,
        base_seed ^ 0xDE17A,
        &mut features,
        runoff.as_deref(),
    )?;
    drop(macro_fine);
    // Final drainage (logic/02 §fine-formation sampled drainage): every fine
    // land cell drains to the sea, and so does the 100 m point-sampled bed.
    // The sampled pass runs last: the published 100 m bed is the authority.
    // Raising its support nodes can leave a few isolated fine pits, which
    // no downstream stage reads.
    drains.fine(&mut g, is_basin)?;
    // logic/02 §world-water arid basins (recipe 7): sediment-filled playas
    // around the sinks of basins whose lakes can never spill. Built on the
    // drained surface, where a flood from the sink rises monotonically to
    // the spill, and drained again before the channels are shaped.
    if !arid_basins.is_empty() {
        arid::carve_pans(
            &mut g,
            arid_basins,
            (SINK_RADIUS_UM as i64, PREPARED_SPACING_UM),
            &mut features,
        )?;
        drains.fine(&mut g, is_basin)?;
        drains.regrade(&mut g, is_basin, 0xF1A7_5007)?;
    }
    // logic/02 §world-water: braided belts and meanders, drained again,
    // then oxbows and karst poljes; their closed basins become protected
    // sinks for every later drainage guarantee.
    let shaped = water::shape_channels_recipe(
        &mut g,
        &relief_q8,
        base_seed ^ 0x3A7E_5000,
        &mut features,
        runoff.as_deref(),
        v9,
    )?;
    drop(relief_q8);
    drains.fine(&mut g, is_basin)?;
    water::shape_basins(&mut g, &shaped, &mut features, runoff.as_deref())?;
    drop(shaped);
    drop(runoff);
    features.index();
    let is_shaped = |x_um: i64, y_um: i64| is_basin(x_um, y_um) || features.is_sink(x_um, y_um);
    drains.fine(&mut g, &is_shaped)?;
    drains.sampled(&mut g, &is_shaped, 0x6EAD_5A00)?;
    // logic/02 §fine-formation glacial lakes: deliberately closed trough
    // basins. Overlapping carve discs also leave secondary hollows, so the
    // drainage guarantees run again with each trough's sink protected.
    let troughs = glacial::trough_lakes_recipe(&mut g, v9)?;
    // The guarantees run once more, with each trough's sink protected: the
    // fine fill also grades the pockets the sampled pass levelled, which it
    // leaves exactly flat, and the last sampled pass keeps the published
    // 100 m bed the authority.
    let is_sink = |x_um: i64, y_um: i64| {
        is_shaped(x_um, y_um) || in_discs(&troughs, TROUGH_SINK_RADIUS_UM, x_um, y_um)
    };
    drains.fine(&mut g, &is_sink)?;
    drains.sampled(&mut g, &is_sink, 0x6EAD_5A01)?;
    water::record_basins(
        &mut features,
        ctx.basins,
        &troughs,
        SINK_RADIUS_UM,
        TROUGH_SINK_RADIUS_UM,
    );
    if !arid_basins.is_empty() {
        for s in &mut features.sinks {
            if s.kind == water::SinkKind::Tectonic
                && arid_basins.iter().any(|b| b.sink == (s.x_um, s.y_um))
            {
                s.kind = water::SinkKind::AridTerminal;
            }
        }
        features.index();
    }
    // logic/02 §fine-formation shore: classes and island census, last, so
    // they describe the published surface.
    let built = shore::Builders {
        volcanoes: ctx.volcanoes,
        deltas: &features.deltas,
        barrier_cells: &littoral.barrier_cells,
    };
    let mut layer = shore::survey_recipe(&g, PREPARED_SPACING_UM, base_seed, &built, v9)?;
    let mut landforms = ctx.landforms;
    landforms.extend(
        troughs
            .iter()
            .map(|&(x_um, y_um)| tektomancer_core::Landform {
                x_um,
                y_um,
                area_km2: 0,
                relief_m: 0,
                kind: tektomancer_core::LandformKind::GlacialTrough,
                cause: tektomancer_core::LandformCause::Glacial,
            }),
    );
    layer.landforms = landforms;
    Ok(Formed {
        lattice: g,
        shore: Some(layer),
        water: Some(features),
    })
}

/// The low ground up to the shelf edge: estuarine infill, valley floors,
/// terraces and passive shelves. Returns the relief mask of the lattice.
fn lowlands(g: &mut Lattice, ctx: &Context<'_>) -> Result<Vec<u8>, FormationError> {
    let (view, base_seed) = (ctx.view, ctx.base_seed);
    let v9 = view.recipe >= Recipe::V9;
    // logic/02 §fine-formation drowned coasts: estuarine infill beyond the
    // relief-dependent ria reach.
    let (macro_fine, relief_q8) = view.on_lattice(g)?;
    coast::infill_recipe(g, &macro_fine, &relief_q8, v9)?;
    drop(macro_fine);
    // Recipe 9 reworks the shore band only near the open sea, and
    // before the terraces, which would otherwise be smoothed with it
    // (review 3.1-5).
    if v9 {
        coast::rework_shore_near(g, -LOWSTAND_MM)?;
    }
    // logic/02 §fine-formation plains (recipe 8): alluvial valley
    // floors scaled to discharge, before the terraces cut their treads
    // and bluffs above the new floors.
    if ctx.plains {
        let setting = |x_um: i64, y_um: i64| plains::Setting {
            belt_m: view.belt_m(x_um, y_um),
            runoff_q8: view
                .runoff_mm(x_um, y_um)
                .map_or(256, |r| i64::from(arid::weight(r))),
            sink: (ctx.is_basin)(x_um, y_um),
        };
        plains::apply(g, &setting, base_seed ^ 0x9A1A_0008)?;
    }
    // logic/02 §fine-formation terraces: lowland terraces, bluffs and
    // flat interfluves on the infilled coastal lowland.
    terrace::apply_recipe(g, &relief_q8, base_seed ^ 0x7E44_0000, v9)?;
    // logic/02 §fine-formation bathymetry: passive shelves shallow
    // toward the margin profile, seen through the same macro warp.
    let shelf = MacroView {
        height: &ctx.shelf.target,
        relief: &ctx.shelf.activity,
        ..*view
    };
    let target = shelf.heights_on(g)?;
    let activity = at_nodes(g.width, g.height, g.spacing_um, |x, y| {
        u8::try_from(shelf.relief_m(x, y).min(255)).unwrap_or(255)
    })?;
    bathymetry::shelf_fill(g, &target, &activity)?;
    if !v9 {
        coast::rework_shore(g, -LOWSTAND_MM)?;
    }
    Ok(relief_q8)
}

/// logic/02 §fine-formation littoral: cliffs, bay beaches, barriers;
/// then §canyons: submarine canyons off the major river mouths.
fn coastline(g: &mut Lattice, ctx: &Context<'_>) -> Result<littoral::Littoral, FormationError> {
    let mouths = coastal::river_mouths(g, &flow::route(g)?);
    let setting = coastal::compute(g, ctx.base_seed, &mouths)?;
    let built = littoral::apply(
        g,
        &setting,
        &mouths,
        ctx.base_seed ^ 0x0117,
        ctx.base_seed,
        ctx.volcanoes,
    )?;
    drop(setting);
    canyon::carve(g, &mouths)?;
    Ok(built)
}

/// The drainage guarantees that run between the finishing stages.
struct Drains {
    base_seed: u64,
    v9: bool,
    /// Recipe-9 fine fills so far: each grades with a seed of its own.
    fills: u64,
}

impl Drains {
    /// Drains every fine node to the sea or a sink. Recipe 9 grades every
    /// fill along a weighted geodesic and regrades its flats after every
    /// fill, not once (review 3.1-3).
    fn fine(&mut self, g: &mut Lattice, is_sink: SinkTest<'_>) -> Result<(), FormationError> {
        if !self.v9 {
            return surface::drain(g, is_sink);
        }
        let flags = surface::sea_and_sinks(g, is_sink)?;
        let (w, h, n) = (g.width, g.height, g.z.len());
        let mut next: Vec<u32> = alloc(n)?;
        let mut closed: Vec<u8> = alloc(n)?;
        self.fills += 1;
        let seed = self.base_seed ^ 0x6EAD_F000 ^ (self.fills << 20);
        grading::fill_graded(&mut g.z, w, h, &flags, 1, seed, &mut next, &mut closed)?;
        flats::regrade(g, &flags, seed ^ 0xF1A7)?;
        // A regraded flat can leave a hillslope cell beside it as a pit.
        grading::fill_graded(&mut g.z, w, h, &flags, 1, seed ^ 1, &mut next, &mut closed)
    }

    /// Regrades the flats of the last fill, which recipe 9 has already done.
    fn regrade(
        &self,
        g: &mut Lattice,
        is_sink: SinkTest<'_>,
        salt: u64,
    ) -> Result<(), FormationError> {
        if !self.v9 {
            let flags = surface::sea_and_sinks(g, is_sink)?;
            flats::regrade(g, &flags, self.base_seed ^ salt)?;
        }
        Ok(())
    }

    /// Drains the published 100 m samples. Recipe 9 alternates the fine fill
    /// and the sampled pass until both drain, so no fine pit hides behind a
    /// raised support node (review 3.1-7).
    fn sampled(
        &self,
        g: &mut Lattice,
        is_sink: SinkTest<'_>,
        salt: u64,
    ) -> Result<usize, FormationError> {
        if self.v9 {
            let seed = self.base_seed ^ salt;
            sampled::drain_fine_and_sampled(g, PREPARED_SPACING_UM, is_sink, seed)
        } else {
            sampled::drain_sampled(g, PREPARED_SPACING_UM, is_sink)
        }
    }
}
