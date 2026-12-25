//! Choosing what stands in for a key a library lacks: each stage keeps its
//! own table of substitutes, nearest first, and walks it here.

use std::collections::VecDeque;

/// The substitute for `key` that `has` accepts: the nearest one `chain`
/// lists for it, else the nearest those would be replaced by in turn.
#[must_use]
pub fn nearest(
    key: &str,
    chain: impl Fn(&str) -> &'static [&'static str],
    has: impl Fn(&str) -> bool,
) -> Option<&'static str> {
    let mut seen = vec![key];
    let mut queue: VecDeque<&'static str> = chain(key).iter().copied().collect();
    while let Some(k) = queue.pop_front() {
        if seen.contains(&k) {
            continue;
        }
        if has(k) {
            return Some(k);
        }
        seen.push(k);
        queue.extend(chain(k));
    }
    None
}
