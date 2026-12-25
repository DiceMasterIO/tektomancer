//! Immutable area-sized climate windows; shared coordinates determine all samples.
use super::budget::BudgetError;
use super::forcing::{apportion, profile_year, LatitudeMilli, Month, PeriodForcing, YearForcing};
use crate::continent::{climate::ContinentClimate, ContinentGrid};
use tektomancer_core::fixed::round_ratio;
use tektomancer_core::hydrology::HydrologyDomain;
use tektomancer_core::{AreaCoord, GlobalCell, KmCoord, LatitudeBand, RainfallMm, TempCentiC};

/// An area's coarse climate halo, independent of final neighbor-area files.
#[derive(Debug, Clone)]
pub struct ForcingWindow {
    origin: KmCoord,
    width: u16,
    height: u16,
    world_width: u32,
    world_height: u32,
    domain: HydrologyDomain,
    band: LatitudeBand,
    nodes: Vec<YearForcing>,
}
fn bad(s: &'static str) -> BudgetError {
    BudgetError::InvalidForcing(s)
}
fn latitude(band: LatitudeBand, row_fine: u32, height: u32) -> Result<LatitudeMilli, BudgetError> {
    let extent = 10_u32
        .checked_mul(height.saturating_sub(1))
        .ok_or(bad("latitude extent"))?;
    let n = i64::from(band.north_deg) * 1000;
    let span = i64::from(band.north_deg - band.south_deg) * 1000;
    let value = n - span * i64::from(row_fine.min(extent)) / i64::from(extent.max(1));
    LatitudeMilli::new(i32::try_from(value).map_err(|_| bad("latitude conversion"))?)
}
impl ForcingWindow {
    /// Precomputes only this area's coarse halo; caller retains it during preparation.
    pub fn for_area(
        grid: &ContinentGrid,
        climate: &ContinentClimate,
        band: LatitudeBand,
        domain: HydrologyDomain,
        area: AreaCoord,
    ) -> Result<Self, BudgetError> {
        let w = u32::try_from(grid.width()).map_err(|_| bad("grid width"))?;
        let h = u32::try_from(grid.height()).map_err(|_| bad("grid height"))?;
        if w == 0 || h == 0 || w > 4000 || h > 4000 {
            return Err(bad("grid dimensions"));
        }
        let max_x = (w * 10).max((w / 51).max(1) * 512);
        let max_y = (h * 10).max((h / 51).max(1) * 512);
        if domain.width_cells < w * 10
            || domain.height_cells < h * 10
            || domain.width_cells > max_x
            || domain.height_cells > max_y
        {
            return Err(bad("forcing domain bounds"));
        }
        let count = usize::try_from(w * h).map_err(|_| bad("grid length"))?;
        if climate.rainfall.len() != count
            || climate.temperature.len() != count
            || climate.ocean_distance_km.len() != count
        {
            return Err(bad("climate grid shape"));
        }
        let fx = u32::try_from(area.x)
            .map_err(|_| bad("negative area column"))?
            .checked_mul(512)
            .ok_or(bad("area column overflow"))?;
        let fy = u32::try_from(area.y)
            .map_err(|_| bad("negative area row"))?
            .checked_mul(512)
            .ok_or(bad("area row overflow"))?;
        if fx >= domain.width_cells || fy >= domain.height_cells {
            return Err(bad("area outside forcing domain"));
        }
        let x0 = (fx / 10).min(w - 1);
        let y0 = (fy / 10).min(h - 1);
        let x1 = ((fx + 512).min(w * 10 - 1) / 10 + 1).min(w - 1);
        let y1 = ((fy + 512).min(h * 10 - 1) / 10 + 1).min(h - 1);
        let width = u16::try_from(x1 - x0 + 1).map_err(|_| bad("forcing window width"))?;
        let height = u16::try_from(y1 - y0 + 1).map_err(|_| bad("forcing window height"))?;
        if width > 55 || height > 55 {
            return Err(bad("forcing window budget"));
        }
        let mut nodes = Vec::with_capacity(usize::from(width) * usize::from(height));
        for y in y0..=y1 {
            let lat = latitude(band, y * 10, h)?;
            for x in x0..=x1 {
                let i = usize::try_from(y * w + x).map_err(|_| bad("forcing grid index"))?;
                nodes.push(profile_year(
                    lat,
                    climate.ocean_distance_km[i],
                    RainfallMm::new(climate.rainfall[i]),
                    TempCentiC::new(climate.temperature[i]),
                )?);
            }
        }
        Ok(Self {
            origin: KmCoord::new(
                u16::try_from(x0).map_err(|_| bad("origin x"))?,
                u16::try_from(y0).map_err(|_| bad("origin y"))?,
            ),
            width,
            height,
            world_width: w,
            world_height: h,
            domain,
            band,
            nodes,
        })
    }
    fn node(&self, x: u32, y: u32) -> Result<&YearForcing, BudgetError> {
        let dx = x
            .checked_sub(u32::from(self.origin.x))
            .ok_or(bad("sample west of halo"))?;
        let dy = y
            .checked_sub(u32::from(self.origin.y))
            .ok_or(bad("sample north of halo"))?;
        if dx >= u32::from(self.width) || dy >= u32::from(self.height) {
            return Err(bad("sample outside forcing halo"));
        }
        let i =
            usize::try_from(dy * u32::from(self.width) + dx).map_err(|_| bad("sample index"))?;
        self.nodes.get(i).ok_or(bad("forcing window storage shape"))
    }
    /// Adds monthly anomalies to the canonical prepared annual temperature.
    /// The caller already removed the coarse altitude lapse and applied the
    /// final physical-height lapse exactly once; this method never adds it again.
    pub fn sample_with_annual_temperature(
        &self,
        at: GlobalCell,
        annual: TempCentiC,
    ) -> Result<YearForcing, BudgetError> {
        let mut year = self.sample(at)?;
        let sum: i32 = year
            .periods
            .iter()
            .map(|p| i32::from(p.temperature.raw()))
            .sum();
        let mean = sum / 12;
        let residual = mean * 12 - sum;
        let lat = latitude(self.band, at.y, self.world_height)?;
        for (m, p) in year.periods.iter_mut().enumerate() {
            let adjustment = if m < usize::try_from(residual.unsigned_abs())
                .map_err(|_| bad("temperature residual"))?
            {
                residual.signum()
            } else {
                0
            };
            let t = i32::from(p.temperature.raw()) - mean + i32::from(annual.raw()) + adjustment;
            let t = i16::try_from(t).map_err(|_| bad("physical monthly temperature"))?;
            *p = PeriodForcing::at(lat, Month::ALL[m], p.precip_um, TempCentiC::new(t))?;
        }
        Ok(year)
    }
    /// Samples the same absolute 100 m point identically from overlapping windows.
    pub fn sample(&self, at: GlobalCell) -> Result<YearForcing, BudgetError> {
        if at.x >= self.domain.width_cells || at.y >= self.domain.height_cells {
            return Err(bad("sample beyond world"));
        }
        let x = at.x.min(self.world_width * 10 - 1);
        let y = at.y.min(self.world_height * 10 - 1);
        let x0 = x / 10;
        let y0 = y / 10;
        let x1 = (x0 + 1).min(self.world_width - 1);
        let y1 = (y0 + 1).min(self.world_height - 1);
        let corners = [
            self.node(x0, y0)?,
            self.node(x1, y0)?,
            self.node(x0, y1)?,
            self.node(x1, y1)?,
        ];
        let (dx, dy) = (x % 10, y % 10);
        let weights = [
            (10 - dx) * (10 - dy),
            dx * (10 - dy),
            (10 - dx) * dy,
            dx * dy,
        ];
        let mut pn = [0_u128; 12];
        let mut tn = [0_i128; 12];
        for (corner, weight) in corners.into_iter().zip(weights) {
            for m in 0..12 {
                pn[m] += u128::from(corner.periods[m].precip_um) * u128::from(weight);
                tn[m] += i128::from(corner.periods[m].temperature.raw()) * i128::from(weight);
            }
        }
        let annual = u32::try_from((pn.iter().sum::<u128>() + 50) / 100)
            .map_err(|_| bad("interpolated annual rain"))?;
        let rain = apportion(pn, 100, annual)?;
        let lat = latitude(self.band, at.y, self.world_height)?;
        let mut periods = [PeriodForcing::default(); 12];
        for m in 0..12 {
            let t = i16::try_from(round_ratio(tn[m], 100))
                .map_err(|_| bad("interpolated temperature"))?;
            periods[m] = PeriodForcing::at(lat, Month::ALL[m], rain[m], TempCentiC::new(t))?;
        }
        Ok(YearForcing { periods })
    }
}
