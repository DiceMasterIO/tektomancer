//! The fine-flow solve's stages in order: cell sources, accepted saddles, the
//! rooted tree and its accumulated annual flow.

use super::*;

impl<R: RoutingStore, F: FlowStore, E> Pass<'_, R, F, E> {
    /// Checks each canonical source against its routing record and stores its
    /// net. Returns the whole-domain net.
    pub(super) fn initialize(
        &mut self,
        mut get_source: impl FnMut(
            &mut R,
            Option<CellIndex>,
        ) -> std::result::Result<Option<CellSource>, E>,
    ) -> Result<i128, R::Error, F::Error, E> {
        let mut count = 0_u32;
        let mut closed = 0_u64;
        let mut absolute = 0_u128;
        let mut total = 0_i128;
        loop {
            self.tick()?;
            let expected = CellIndex::new(count, self.extent);
            let Some(source) = get_source(self.routing, expected).map_err(FlowError::Stream)?
            else {
                break;
            };
            if count >= self.extent.cells() || source.at.raw() != count {
                return Err(FlowError::Invalid("source order/count"));
            }
            count += 1;
            let terrain = self.terrain(source.at)?;
            let receiver = terrain
                .receiver(self.extent, source.at)
                .ok_or(FlowError::Invalid("unresolved source receiver"))?;
            if terrain.owner().is_none() {
                return Err(FlowError::Invalid("unresolved source owner"));
            }
            let mut row = FlowRecord::default();
            if terrain.is_marine() {
                if source.precipitation.0 != 0
                    || source.land_loss.0 != 0
                    || source.evaporation.0 != 0
                    || source.marginal.0 != 0
                    || source.wet.is_some()
                {
                    return Err(FlowError::Invalid("marine source"));
                }
            } else {
                self.work.cells += 1;
                if receiver == Receiver::Stop(OutletKind::ClosedDepression) {
                    if terrain.owner() != Some(source.at) {
                        return Err(FlowError::Invalid("terminal owner"));
                    }
                    closed += 1;
                }
                if source.land_loss.0 > source.precipitation.0 {
                    return Err(FlowError::Invalid("land loss exceeds precipitation"));
                }
                if source.wet.is_none() {
                    row.metrics.scalar_annual =
                        u64::try_from(source.precipitation.0 - source.land_loss.0)
                            .map_err(|_| FlowError::Limit)?;
                }
                if source.marginal.0 != 0
                    && (receiver != Receiver::Stop(OutletKind::ClosedDepression)
                        || terrain.owner() != Some(source.at))
                {
                    return Err(FlowError::Invalid("nonterminal marginal debit"));
                }
                let positive =
                    i128::try_from(source.precipitation.0).map_err(|_| FlowError::Limit)?;
                let loss = i128::try_from(if source.wet.is_some() {
                    source.evaporation.0
                } else {
                    source.land_loss.0
                })
                .map_err(|_| FlowError::Limit)?;
                let marginal = i128::try_from(source.marginal.0).map_err(|_| FlowError::Limit)?;
                row.net = positive
                    .checked_sub(loss)
                    .and_then(|n| n.checked_sub(marginal))
                    .ok_or(FlowError::Limit)?;
                if let Some((lake, surface)) = source.wet {
                    if surface <= terrain.height() {
                        return Err(FlowError::Invalid("nonpositive wet depth"));
                    }
                    row.lake = Some(lake);
                    row.surface_mm = surface;
                }
                absolute = absolute
                    .checked_add(row.net.unsigned_abs())
                    .ok_or(FlowError::Limit)?;
                if absolute > self.limits.absolute_litres {
                    return Err(FlowError::Limit);
                }
                total = total.checked_add(row.net).ok_or(FlowError::Limit)?;
            }
            self.write(source.at, row)?;
        }
        if count != self.extent.cells() || closed != self.limits.accepted_edges {
            return Err(FlowError::Invalid("missing source/terminal count"));
        }
        Ok(total)
    }
    /// Marks each accepted saddle on the rows of its two physical endpoints.
    pub(super) fn select(
        &mut self,
        saddles: impl IntoIterator<Item = std::result::Result<Saddle, E>>,
    ) -> Result<(), R::Error, F::Error, E> {
        let mut saddles = saddles.into_iter();
        let mut edge_count = 0_u64;
        let mut previous = None;
        loop {
            self.tick()?;
            let Some(edge) = saddles.next() else { break };
            let edge = edge.map_err(FlowError::Stream)?;
            if edge_count >= self.limits.accepted_edges || !edge.is_canonical(self.extent) {
                return Err(FlowError::Invalid("saddle count/codec"));
            }
            self.tick()?;
            let key = edge_key(self.extent, edge);
            if previous.is_some_and(|v| v >= key) {
                return Err(FlowError::Invalid("saddle order"));
            }
            previous = Some(key);
            edge_count += 1;
            let Node::Closed(left) = edge.left else {
                return Err(FlowError::Invalid("saddle source"));
            };
            let from = self.terrain(edge.from)?;
            if from.is_marine() || from.owner() != Some(left) {
                return Err(FlowError::Invalid("saddle source ownership"));
            }
            let mut left_row = self.read(edge.from)?;
            if let Some(to) = edge.to {
                let target = self.terrain(to)?;
                if edge.sill_mm != from.height().max(target.height()) {
                    return Err(FlowError::Invalid("saddle physical sill"));
                }
                match edge.right {
                    Node::Closed(right) => {
                        if target.is_marine() || target.owner() != Some(right) {
                            return Err(FlowError::Invalid("saddle target ownership"));
                        }
                    }
                    Node::Exterior => {
                        let owner = target
                            .owner()
                            .ok_or(FlowError::Invalid("open target owner"))?;
                        let terminal = self.terrain(owner)?;
                        if !matches!(
                            terminal.receiver(self.extent, owner),
                            Some(Receiver::Stop(
                                OutletKind::DomainExport | OutletKind::MarineEntry
                            ))
                        ) {
                            return Err(FlowError::Invalid("saddle open target"));
                        }
                    }
                }
                let direction = self.direction(edge.from, to)?;
                if left_row.selected & (1 << direction) != 0 {
                    return Err(FlowError::Invalid("duplicate selected edge"));
                }
                left_row.selected |= 1 << direction;
                self.write(edge.from, left_row)?;
                if !target.is_marine() {
                    let mut right_row = self.read(to)?;
                    if right_row.selected & (1 << (7 - direction)) != 0 {
                        return Err(FlowError::Invalid("duplicate reverse selected edge"));
                    }
                    right_row.selected |= 1 << (7 - direction);
                    self.write(to, right_row)?;
                }
            } else {
                if edge.sill_mm != from.height()
                    || !self.extent.on_rim(self.extent.cell(edge.from))
                    || left_row.exterior
                {
                    return Err(FlowError::Invalid("invalid actual boundary saddle"));
                }
                left_row.exterior = true;
                self.write(edge.from, left_row)?;
            }
        }
        if edge_count != self.limits.accepted_edges {
            return Err(FlowError::Invalid("missing saddles"));
        }
        Ok(())
    }
    /// Roots every cell of the fine tree at its real exterior edge, breadth
    /// first. Returns the count of cells left on the frontier tape.
    pub(super) fn root(&mut self) -> Result<u32, R::Error, F::Error, E> {
        self.tick()?;
        self.routing
            .clear(Tape::Frontier)
            .map_err(FlowError::Routing)?;
        for at in self.extent.indices() {
            self.tick()?;
            if self.terrain(at)?.is_marine() {
                continue;
            }
            if self.connections(at)?.boundary.is_some() {
                let mut row = self.read(at)?;
                row.visited = true;
                self.write(at, row)?;
                self.push(at)?;
            }
        }
        let mut head = 0_u32;
        while head < self.routing.len(Tape::Frontier) {
            let at = self.get(head)?;
            head += 1;
            let parent = self.read(at)?.parent;
            for to in self.connections(at)?.neighbors.into_iter().flatten() {
                self.tick()?;
                let mut child = self.read(to)?;
                if !child.visited {
                    child.visited = true;
                    child.parent = Some(at);
                    self.write(to, child)?;
                    self.push(to)?;
                } else if parent != Some(to) && child.parent != Some(at) {
                    return Err(FlowError::Invalid("cycle in fine tree"));
                }
            }
        }
        if u64::from(head) != self.work.cells {
            return Err(FlowError::Invalid("disconnected fine tree"));
        }
        Ok(head)
    }
    /// Sums nets from the leaves of the rooted tree to its exterior edges.
    pub(super) fn accumulate(
        &mut self,
        cells: u32,
        mut output: impl FnMut(DirectedFlow) -> std::result::Result<(), E>,
    ) -> Result<(), R::Error, F::Error, E> {
        for position in (0..cells).rev() {
            let at = self.get(position)?;
            let row = self.read(at)?;
            if let Some(parent) = row.parent {
                let mut target = self.read(parent)?;
                target.net = target.net.checked_add(row.net).ok_or(FlowError::Limit)?;
                self.write(parent, target)?;
                if row.net > 0 {
                    self.emit(
                        at,
                        FlowTarget::Cell(self.extent.cell(parent)),
                        row.net.unsigned_abs(),
                        &mut output,
                    )?;
                } else if row.net < 0 {
                    self.emit(
                        parent,
                        FlowTarget::Cell(self.extent.cell(at)),
                        row.net.unsigned_abs(),
                        &mut output,
                    )?;
                }
            } else {
                if row.net < 0 {
                    return Err(FlowError::Invalid("external import"));
                }
                let boundary = self
                    .connections(at)?
                    .boundary
                    .ok_or(FlowError::Invalid("root lacks physical boundary"))?;
                self.work.exterior_litres = self
                    .work
                    .exterior_litres
                    .checked_add(row.net.unsigned_abs())
                    .ok_or(FlowError::Limit)?;
                self.emit(at, boundary, row.net.unsigned_abs(), &mut output)?;
            }
        }
        Ok(())
    }
}
