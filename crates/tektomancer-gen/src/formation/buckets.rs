//! The height-ordered cell queue of the depression floods (logic/02
//! §fine-formation drainage), shared by the plain fill
//! ([`super::drainage::fill`]) and recipe 9's graded one
//! ([`super::grading::fill_graded`]).

use rayon::prelude::*;

use super::drainage::FIXED;
use super::lattice::alloc;
use super::FormationError;

/// Exact millimetre bucket queue of a depression flood: one
/// first-in-first-out list per millimetre of the lattice's height range,
/// threaded through `next`. Cells a flood raises may leave that range, so
/// they never enter it: every flood serves them from a queue of its own.
pub(super) struct Buckets<'a> {
    /// Height of the first bucket.
    lo: i64,
    /// No bucket below this one holds a cell.
    first: usize,
    head: Vec<u32>,
    tail: Vec<u32>,
    next: &'a mut [u32],
}

/// End of a bucket's list.
const NONE: u32 = u32::MAX;

impl<'a> Buckets<'a> {
    /// The queue at the start of a flood of `z`: every fixed cell is closed
    /// and waits at its height. `None` for an empty lattice.
    pub(super) fn of_fixed(
        z: &[i32],
        flags: &[u8],
        next: &'a mut [u32],
        closed: &mut [u8],
    ) -> Result<Option<Self>, FormationError> {
        if z.is_empty() {
            return Ok(None);
        }
        let (lo, hi) = z
            .par_iter()
            .fold(|| (i32::MAX, i32::MIN), |(a, b), &v| (a.min(v), b.max(v)))
            .reduce(
                || (i32::MAX, i32::MIN),
                |(a, b), (c, d)| (a.min(c), b.max(d)),
            );
        let range = usize::try_from(i64::from(hi) - i64::from(lo) + 1)
            .map_err(|_| FormationError::ArithmeticOverflow)?;
        let mut queue = Self {
            lo: i64::from(lo),
            first: 0,
            head: alloc(range)?,
            tail: alloc(range)?,
            next,
        };
        queue.head.fill(NONE);
        closed.fill(0);
        for (i, &zi) in z.iter().enumerate() {
            if flags[i] & FIXED != 0 {
                closed[i] = 1;
                queue.push(zi, i);
            }
        }
        Ok(Some(queue))
    }

    /// Queues cell `i` at its original height `zi`.
    pub(super) fn push(&mut self, zi: i32, i: usize) {
        let b = usize::try_from(i64::from(zi) - self.lo).unwrap_or(0);
        self.next[i] = NONE;
        if self.head[b] == NONE {
            self.head[b] = i as u32;
        } else {
            self.next[self.tail[b] as usize] = i as u32;
        }
        self.tail[b] = i as u32;
        self.first = self.first.min(b);
    }

    /// Height of the lowest cell waiting.
    pub(super) fn level(&mut self) -> Option<i64> {
        while *self.head.get(self.first)? == NONE {
            self.first += 1;
        }
        Some(self.lo + self.first as i64)
    }

    /// Takes the first cell at the lowest height.
    pub(super) fn pop(&mut self) -> Option<usize> {
        self.level()?;
        let c = self.head[self.first] as usize;
        self.head[self.first] = self.next[c];
        Some(c)
    }
}
