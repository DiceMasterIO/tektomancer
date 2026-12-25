//! Paged lookup of a parent's child span in the finished span file, and the
//! 24-byte span row codec.
use super::*;
use std::io::{Read, Seek, SeekFrom};

impl DiskChildLinks {
    fn span_row(&mut self, index: u64) -> Result<(u64, TableSpan)> {
        let Stage::Ready { file, spans, links } = &mut self.stage else {
            return Err(ChildError::Invalid("unfinished"));
        };
        let page = index / PAGE_ROWS;
        if self.cache_page != Some(page) {
            let first = mul(page, PAGE_ROWS)?;
            let rows = (*spans - first).min(PAGE_ROWS);
            let bytes = size(mul(rows, 24)?)?;
            self.budget.io(0)?;
            file.seek(SeekFrom::Start(mul(first, 24)?))?;
            self.budget.io(bytes)?;
            file.read_exact(&mut self.cache[..bytes])?;
            let mut start = None;
            let mut previous = None;
            for row in self.cache[..bytes].as_chunks().0 {
                let (parent, span) = decode_span(row, *links)?;
                if let Some((old, end)) = previous {
                    if self.budget.compare(&old, &parent)? != Ordering::Less || end != span.offset {
                        return Err(ChildError::Corrupt("span page order"));
                    }
                }
                start = start.or(Some(span.offset));
                previous = Some((parent, add(span.offset, span.count)?));
            }
            if (first == 0 && start != Some(0))
                || (first + rows == *spans && previous.is_none_or(|(_, end)| end != *links))
            {
                return Err(ChildError::Corrupt("span coverage"));
            }
            self.cache_page = Some(page);
            self.cache_rows = size(rows)?;
        }
        let at = size(index % PAGE_ROWS)?;
        if at >= self.cache_rows {
            return Err(ChildError::Corrupt("span row index"));
        }
        decode_span(&self.cache.as_chunks().0[at], *links)
    }
    /// Returns the exact child slice; an absent parent has canonical span `(0,0)`.
    ///
    /// # Errors
    /// Unfinished/poisoned state, malformed private bytes and exhausted runtime lookup budgets fail.
    pub fn span(&mut self, parent: BasinId) -> Result<TableSpan> {
        let result = self.span_inner(parent);
        self.abort(result)
    }
    fn span_inner(&mut self, parent: BasinId) -> Result<TableSpan> {
        let (mut lo, mut hi) = match self.stage {
            Stage::Ready { spans, .. } => (0, spans),
            Stage::Writing(_) => return Err(ChildError::Invalid("unfinished")),
            Stage::Poisoned => return Err(ChildError::Poisoned),
        };
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let (key, value) = self.span_row(mid)?;
            match self.budget.compare(&key, &parent.0)? {
                Ordering::Less => lo = mid + 1,
                Ordering::Greater => hi = mid,
                Ordering::Equal => return Ok(value),
            }
        }
        Ok(TableSpan {
            offset: 0,
            count: 0,
        })
    }
}

pub(super) fn write_span(
    writer: &mut Writer,
    parent: u64,
    offset: u64,
    count: u64,
    budget: &mut Budget,
) -> Result<()> {
    let mut bytes = [0; 24];
    bytes[..8].copy_from_slice(&parent.to_le_bytes());
    bytes[8..16].copy_from_slice(&offset.to_le_bytes());
    bytes[16..].copy_from_slice(&count.to_le_bytes());
    writer.row(&bytes, budget)
}
fn decode_span(row: &[u8; SPAN_BYTES], links: u64) -> Result<(u64, TableSpan)> {
    let words = row.as_chunks::<8>().0;
    let [parent, offset, count] = [0, 1, 2].map(|i| u64::from_le_bytes(words[i]));
    if count == 0 || add(offset, count)? > links {
        return Err(ChildError::Corrupt("span bounds"));
    }
    Ok((parent, TableSpan { offset, count }))
}
