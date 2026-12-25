//! The build's stages in order, over temporary ordinals: leaves first, then
//! binary joins, each a greater ordinal than its two components.

use super::*;

impl<S: Store> Pass<'_, S> {
    /// Stores one union and one node row per closed terminal, and Exterior.
    pub(super) fn load(
        &mut self,
        minima: impl IntoIterator<Item = std::result::Result<Minimum, S::Error>>,
    ) -> Result<(), S::Error> {
        let mut count = 0;
        let mut last = None;
        for input in minima {
            let m = input.map_err(BuildError::Backend)?;
            if count >= self.leaves || !self.extent.holds(m.at) || last.is_some_and(|v| v >= m.at) {
                return Err(BuildError::Invalid("minimum count/order/extent"));
            }
            last = Some(m.at);
            self.op(|s| s.put_union(count, UnionRow::root(count, Some(m))))?;
            let node = NodeRow::new(self.extent.cell(m.at), m.floor_mm, m.floor_mm, true);
            self.op(|s| s.put_node(count, node))?;
            count += 1;
        }
        if count != self.leaves {
            return Err(BuildError::Invalid("missing minima"));
        }
        self.op(|s| s.put_union(count, UnionRow::root(count, None)))
    }
    /// Replays the accepted edges in order: joins the components they connect,
    /// binds each component's outward spill and ends one elder family per edge.
    /// Returns the number of node rows.
    pub(super) fn join(
        &mut self,
        edges: impl IntoIterator<Item = std::result::Result<Saddle, S::Error>>,
        max_nodes: u64,
    ) -> Result<u64, S::Error> {
        let extent = self.extent;
        let mut nodes = self.leaves;
        let mut previous = None;
        for input in edges {
            let e = input.map_err(BuildError::Backend)?;
            if self.work.edges >= self.leaves {
                return Err(BuildError::Invalid("too many MST edges"));
            }
            let key = edge_key(extent, e);
            if !e.is_canonical(extent) || previous.is_some_and(|v| v >= key) {
                return Err(BuildError::Invalid("MST witness/order"));
            }
            previous = Some(key);
            self.work.edges += 1;
            let a = self.node_index(e.left)?;
            let b = self.node_index(e.right)?;
            let ra = self.root(a, None)?;
            let rb = self.root(b, None)?;
            if ra == rb {
                return Err(BuildError::Invalid("cycle in accepted MST"));
            }
            let ua = self.pin(ra, e.sill_mm)?;
            let ub = self.pin(rb, e.sill_mm)?;
            let parent = match (ua.component, ub.component) {
                (Some(ca), Some(cb)) => {
                    if nodes >= max_nodes {
                        return Err(BuildError::Invalid("too many joins"));
                    }
                    let (na, nb) = (self.n(ca)?, self.n(cb)?);
                    let floor = |n: &NodeRow| (n.floor_mm, anchor_key(n.anchor));
                    let low = if floor(&na) <= floor(&nb) { na } else { nb };
                    let join = NodeRow::new(low.anchor, low.floor_mm, e.sill_mm, false);
                    self.op(|s| s.put_node(nodes, join))?;
                    nodes += 1;
                    Some(nodes - 1)
                }
                _ => None,
            };
            if let Some(c) = ua.component {
                let source_base = self.base(a, e.sill_mm)?;
                self.set_spill(
                    c,
                    parent,
                    PendingSpill {
                        from: e.from,
                        to: e.to,
                        sill_mm: e.sill_mm,
                        source_base,
                    },
                )?;
            }
            if let Some(c) = ub.component {
                let source_base = self.base(b, e.sill_mm)?;
                self.set_spill(
                    c,
                    parent,
                    PendingSpill {
                        from: e
                            .to
                            .ok_or(BuildError::Invalid("missing right source endpoint"))?,
                        to: Some(e.from),
                        sill_mm: e.sill_mm,
                        source_base,
                    },
                )?;
            }
            // Elder-family death is independent of the binary containment join.
            // Exterior always survives, even for the i32::MIN closed-floor extreme.
            let elder_key = |r: UnionRow| {
                r.minimum
                    .map_or((i32::MIN, 0), |m| (m.floor_mm, extent.anchor_key(m.at)))
            };
            let a_elder = self.u(ua.elder)?;
            let b_elder = self.u(ub.elder)?;
            let a_survives = ua.elder == self.leaves
                || (ub.elder != self.leaves && elder_key(a_elder) < elder_key(b_elder));
            let (winner, loser, losing_component, from, to) = if a_survives {
                (
                    ua.elder,
                    ub.elder,
                    b,
                    e.to.ok_or(BuildError::Invalid("missing younger source"))?,
                    Some(e.from),
                )
            } else {
                (ub.elder, ua.elder, a, e.from, e.to)
            };
            let elder_parent = if winner == self.leaves {
                None
            } else {
                let m = self
                    .u(winner)?
                    .minimum
                    .ok_or(BuildError::Invalid("elder minimum absent"))?;
                Some(BasinId(extent.anchor_key(m.at)))
            };
            let mut dead = self.u(loser)?;
            if dead.elder_death.is_some() {
                return Err(BuildError::Invalid("elder died twice"));
            }
            dead.elder_death = Some(ElderDeath {
                parent: elder_parent,
                spill: PendingSpill {
                    from,
                    to,
                    sill_mm: e.sill_mm,
                    source_base: self.base(losing_component, e.sill_mm)?,
                },
            });
            self.op(|s| s.put_union(loser, dead))?;
            // Reload: a leaf-family update may share one of these union-root rows.
            let ua = self.u(ra)?;
            let ub = self.u(rb)?;
            let (root, mut ur, child, mut uc) =
                if (ua.rank, std::cmp::Reverse(ra)) >= (ub.rank, std::cmp::Reverse(rb)) {
                    (ra, ua, rb, ub)
                } else {
                    (rb, ub, ra, ua)
                };
            ur.elder = winner;
            if ur.rank == uc.rank {
                ur.rank = ur
                    .rank
                    .checked_add(1)
                    .ok_or(BuildError::Invalid("union rank overflow"))?;
            }
            ur.component = parent;
            uc.parent = root;
            uc.joined_at = Some(e.sill_mm);
            self.op(|s| s.put_union(root, ur))?;
            self.op(|s| s.put_union(child, uc))?;
        }
        if self.work.edges != self.leaves {
            return Err(BuildError::Invalid("MST does not reach exterior"));
        }
        let outer = self.root(self.leaves, None)?;
        if self.u(outer)?.component.is_some() {
            return Err(BuildError::Invalid("unclosed physical component"));
        }
        Ok(nodes)
    }
    /// Names every node of positive capacity and transfers a zero-height
    /// join's outward witness to its pre-event source, bottom-up: a later
    /// enclosing zero join overrides the same source.
    pub(super) fn retain(&mut self, nodes: u64) -> Result<(), S::Error> {
        let mut internal = 0;
        for i in 0..nodes {
            let mut n = self.n(i)?;
            let spill = n
                .spill
                .ok_or(BuildError::Invalid("node lacks physical spill"))?;
            if spill.sill_mm < n.birth_mm {
                return Err(BuildError::Invalid("spill below birth"));
            }
            if n.leaf && spill.sill_mm == n.birth_mm {
                return Err(BuildError::Invalid(
                    "zero-capacity closed receiver terminal",
                ));
            }
            if spill.sill_mm == n.birth_mm {
                if spill.source_base >= i {
                    return Err(BuildError::Invalid("invalid pre-event source"));
                }
                let mut source = self.n(spill.source_base)?;
                if source.birth_mm >= spill.sill_mm
                    || source.spill.map(|v| v.sill_mm) != Some(spill.sill_mm)
                {
                    return Err(BuildError::Invalid(
                        "coalesced spill changes physical event",
                    ));
                }
                source.spill = Some(spill);
                self.op(|s| s.put_node(spill.source_base, source))?;
            } else {
                n.id = Some(if n.leaf {
                    BasinId(anchor_key(n.anchor))
                } else {
                    let id = BasinId(INTERNAL | internal);
                    internal += 1;
                    id
                });
            }
            self.op(|s| s.put_node(i, n))?;
        }
        Ok(())
    }
    /// Links every retained node to its nearest retained parent. Parents have
    /// greater temporary ordinals, so one descending pass resolves every
    /// contracted chain without an O(depth) walk per leaf.
    pub(super) fn link(&mut self, nodes: u64) -> Result<(), S::Error> {
        for i in (0..nodes).rev() {
            let mut n = self.n(i)?;
            n.retained_parent = if let Some(parent) = n.parent {
                if parent <= i || parent >= nodes {
                    return Err(BuildError::Invalid("invalid temporary parent"));
                }
                let r = self.n(parent)?;
                if r.id.is_some() {
                    Some(parent)
                } else {
                    r.retained_parent
                }
            } else {
                None
            };
            self.op(|s| s.put_node(i, n))?;
            if let (Some(id), Some(parent)) = (n.id, n.retained_parent) {
                let pid = self
                    .n(parent)?
                    .id
                    .ok_or(BuildError::Invalid("missing retained parent identity"))?;
                self.op(|s| s.link(pid, id))?;
                self.work.links += 1;
            }
        }
        let links = self.work.links;
        self.op(|s| s.finish_links(links))
    }
    /// Emits every retained node with its bound spill and its child span.
    pub(super) fn emit_nodes(
        &mut self,
        nodes: u64,
        resolve: &mut impl FnMut(Witness) -> std::result::Result<BoundSpill, S::Error>,
    ) -> Result<(), S::Error> {
        for i in 0..nodes {
            let n = self.n(i)?;
            let Some(id) = n.id else { continue };
            let spill = n
                .spill
                .ok_or(BuildError::Invalid("retained node lacks spill"))?;
            let spill = self.bind(id, n.anchor, spill, resolve)?;
            let children = self.op(|s| s.child_span(id))?;
            children
                .validate_total(self.work.links)
                .map_err(|_| BuildError::Invalid("child span leaves table"))?;
            if (n.leaf && children.count != 0) || (!n.leaf && children.count < 2) {
                return Err(BuildError::Invalid("invalid coalesced child count"));
            }
            let parent = match n.retained_parent {
                Some(at) => self.n(at)?.id,
                None => None,
            };
            let row = BasinNodeRow {
                id,
                parent,
                anchor: n.anchor,
                floor: HeightMm::new(n.floor_mm),
                children,
                spill: Some(spill),
            };
            self.op(|s| s.emit(row))?;
        }
        Ok(())
    }
    /// Emits every leaf's elder family with the bound spill that ended it.
    pub(super) fn emit_elders(
        &mut self,
        resolve: &mut impl FnMut(Witness) -> std::result::Result<BoundSpill, S::Error>,
    ) -> Result<(), S::Error> {
        for i in 0..self.leaves {
            let u = self.u(i)?;
            let minimum = u
                .minimum
                .ok_or(BuildError::Invalid("leaf minimum absent"))?;
            let death = u
                .elder_death
                .ok_or(BuildError::Invalid("leaf elder death absent"))?;
            let leaf = BasinId(self.extent.anchor_key(minimum.at));
            if death.spill.sill_mm <= minimum.floor_mm {
                return Err(BuildError::Invalid("elder spill not above leaf floor"));
            }
            // An elder can die through a different constituent after another
            // join at this same sill. Validate the actual source's pinned
            // pre-event component, while preserving the dying elder identity.
            let source = self.n(death.spill.source_base)?.anchor;
            let spill = self.bind(leaf, source, death.spill, resolve)?;
            let row = ElderLink {
                leaf,
                elder_parent: death.parent,
                spill,
            };
            self.op(|s| s.emit_elder(row))?;
        }
        Ok(())
    }
    /// Resolves the receiving account of one stored spill and checks that the
    /// resolver kept its geometry and the pre-event components it connects.
    fn bind(
        &mut self,
        source: BasinId,
        source_anchor: GlobalCell,
        spill: PendingSpill,
        resolve: &mut impl FnMut(Witness) -> std::result::Result<BoundSpill, S::Error>,
    ) -> Result<SpillConnection, S::Error> {
        let witness = Witness {
            source,
            source_anchor,
            from: self.extent.cell(spill.from),
            to: spill.to.map(|at| self.extent.cell(at)),
            sill: HeightMm::new(spill.sill_mm),
        };
        let bound = resolve(witness).map_err(BuildError::Backend)?;
        let spill = bound.spill;
        if spill.from != witness.from || spill.to != witness.to || spill.sill != witness.sill {
            return Err(BuildError::Invalid("resolver changed physical witness"));
        }
        let exports = spill.receiving == ReceivingAccount::DomainExport;
        if spill.to.is_none() && !(exports && self.extent.on_rim(spill.from)) {
            return Err(BuildError::Invalid("absent spill target is not rim export"));
        }
        if spill.to.is_some() && exports {
            return Err(BuildError::Invalid("domain export has modeled target"));
        }
        if spill.receiving == ReceivingAccount::Lake(source) {
            return Err(BuildError::Invalid("spill returns to same component"));
        }
        self.check_binding(witness, bound)?;
        Ok(spill)
    }
}
