//! Bounded external merge sort of fixed-width rows, shared by the accepted MST
//! witnesses and the basin child links.
//!
//! A full batch is sorted in memory and written as one run; eight runs at a
//! time are then merged until one is left. Equal rows are refused, never
//! dropped. Every file call and key comparison is charged to the owner's budget
//! before it happens. The parent transaction owns the files, including those an
//! error leaves behind; dropping a writer never flushes its buffer.
use std::{
    cmp::Ordering,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// Runs merged at a time.
pub(crate) const FAN_IN: u64 = 8;
/// Bytes buffered by each reader and writer.
const BLOCK: usize = 4096;

/// Requested work, including the attempt that failed.
#[derive(Clone, Copy, Debug, Default)]
pub struct SortWork {
    /// Buffered read/write bytes.
    pub io_bytes: u128,
    /// Explicit filesystem calls, including metadata, seek, sync and deletion.
    pub io_operations: u64,
    /// Key comparisons, including those of sorting a batch.
    pub comparisons: u64,
}

/// What the sort refuses; each owner reports it as its own typed error.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Refusal {
    Overflow,
    Invalid(&'static str),
    Limit(&'static str),
    Duplicate,
    Corrupt(&'static str),
}
pub(crate) fn add(a: u64, b: u64) -> Result<u64, Refusal> {
    a.checked_add(b).ok_or(Refusal::Overflow)
}
pub(crate) fn mul(a: u64, b: u64) -> Result<u64, Refusal> {
    a.checked_mul(b).ok_or(Refusal::Overflow)
}
pub(crate) fn size(n: u64) -> Result<usize, Refusal> {
    usize::try_from(n).map_err(|_| Refusal::Overflow)
}
pub(crate) fn path_bytes(path: &Path) -> Result<u64, Refusal> {
    u64::try_from(path.as_os_str().as_encoded_bytes().len()).map_err(|_| Refusal::Overflow)
}
/// Merge passes, and so comparisons per row, of sorting a nonempty batch.
pub(crate) fn batch_passes(rows: u64) -> u64 {
    u64::from(64 - (rows - 1).leading_zeros())
}

/// An owner's ceilings with the work charged against them.
pub(crate) trait SortBudget {
    type Error: From<Refusal> + From<std::io::Error>;
    /// The admitted work and the work so far.
    fn account(&mut self) -> (SortWork, &mut SortWork);
    fn io(&mut self, bytes: usize) -> Result<(), Self::Error> {
        let (limit, work) = self.account();
        let bytes = work
            .io_bytes
            .checked_add(bytes as u128)
            .ok_or(Refusal::Overflow)?;
        if bytes > limit.io_bytes || work.io_operations >= limit.io_operations {
            return Err(Refusal::Limit("I/O").into());
        }
        work.io_bytes = bytes;
        work.io_operations += 1;
        Ok(())
    }
    fn compare<T: Ord>(&mut self, a: &T, b: &T) -> Result<Ordering, Self::Error> {
        let (limit, work) = self.account();
        if work.comparisons >= limit.comparisons {
            return Err(Refusal::Limit("comparisons").into());
        }
        work.comparisons += 1;
        Ok(a.cmp(b))
    }
}

/// One kind of sorted row: its files, its codec and its canonical order.
pub(crate) trait RunFormat: Copy {
    type Budget: SortBudget;
    type Row: Copy;
    type Key: Ord;
    /// One encoded row of [`Self::WIDTH`] bytes.
    type Bytes: AsRef<[u8]>;
    /// Leading bytes of a run, naming its extent and row count; may be empty.
    type Header: AsRef<[u8]>;
    const WIDTH: usize;
    /// Stem of the private run file names.
    const STEM: &'static str;
    /// How the owner reports a run whose file length is not its row count's.
    const WRONG_LENGTH: &'static str;
    /// How the owner reports a run whose rows do not ascend.
    const WRONG_ORDER: &'static str;
    fn header(self, rows: u64) -> Self::Header;
    fn encode(self, row: Self::Row) -> Self::Bytes;
    /// The checked row of one encoding, or why it is corrupt.
    fn decode(self, bytes: &[u8]) -> Result<Self::Row, &'static str>;
    fn key(self, row: Self::Row) -> Self::Key;
    /// Charges and makes one comparison in canonical order.
    fn compare(
        self,
        a: Self::Row,
        b: Self::Row,
        budget: &mut Self::Budget,
    ) -> Outcome<Ordering, Self> {
        budget.compare(&self.key(a), &self.key(b))
    }
}
type Outcome<T, F> = Result<T, <<F as RunFormat>::Budget as SortBudget>::Error>;
fn run_length<F: RunFormat>(header: &F::Header, rows: u64) -> Result<u64, Refusal> {
    add(header.as_ref().len() as u64, mul(F::WIDTH as u64, rows)?)
}

/// One fresh private file written through a fixed buffer. Runs are written
/// row by row in their format `F`; [`Self::put`] serves plain byte tables.
pub(crate) struct Writer<F> {
    pub(crate) file: File,
    buffer: Vec<u8>,
    written: u64,
    format: F,
}
impl<F> Writer<F> {
    pub(crate) fn open<B: SortBudget>(
        path: &Path,
        format: F,
        budget: &mut B,
    ) -> Result<Self, B::Error> {
        budget.io(0)?;
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        Ok(Self {
            file,
            buffer: Vec::with_capacity(BLOCK),
            written: 0,
            format,
        })
    }
    /// Buffers one row, which is never split across two file calls.
    pub(crate) fn put<B: SortBudget>(
        &mut self,
        row: &[u8],
        budget: &mut B,
    ) -> Result<(), B::Error> {
        if self.buffer.len() + row.len() > BLOCK {
            self.flush(budget)?;
        }
        self.buffer.extend_from_slice(row);
        Ok(())
    }
    fn flush<B: SortBudget>(&mut self, budget: &mut B) -> Result<(), B::Error> {
        if !self.buffer.is_empty() {
            budget.io(self.buffer.len())?;
            self.file.write_all(&self.buffer)?;
            self.written = add(self.written, self.buffer.len() as u64)?;
            self.buffer.clear();
        }
        Ok(())
    }
    /// Flushes, syncs and checks that exactly `length` bytes are stored.
    pub(crate) fn close<B: SortBudget>(
        mut self,
        length: u64,
        budget: &mut B,
    ) -> Result<(), B::Error> {
        self.flush(budget)?;
        if self.written != length {
            return Err(Refusal::Corrupt("writer count").into());
        }
        budget.io(0)?;
        self.file.sync_all()?;
        budget.io(0)?;
        if self.file.metadata()?.len() != length {
            return Err(Refusal::Corrupt("writer length").into());
        }
        Ok(())
    }
}
impl<F: RunFormat> Writer<F> {
    pub(crate) fn create(
        path: &Path,
        format: F,
        rows: u64,
        budget: &mut F::Budget,
    ) -> Outcome<Self, F> {
        let mut writer = Self::open(path, format, budget)?;
        writer.put(format.header(rows).as_ref(), budget)?;
        Ok(writer)
    }
    pub(crate) fn row(&mut self, row: F::Row, budget: &mut F::Budget) -> Outcome<(), F> {
        self.put(self.format.encode(row).as_ref(), budget)
    }
    pub(crate) fn finish(self, rows: u64, budget: &mut F::Budget) -> Outcome<(), F> {
        let length = run_length::<F>(&self.format.header(rows), rows)?;
        self.close(length, budget)
    }
}

/// A checked sequential pass over one run.
pub(crate) struct Reader<F: RunFormat> {
    file: File,
    format: F,
    buffer: Vec<u8>,
    at: usize,
    end: usize,
    remaining: u64,
    /// The row last read: none before the first and after the last one.
    pub(crate) head: Option<F::Row>,
}
impl<F: RunFormat> Reader<F> {
    pub(crate) fn open(
        path: &Path,
        format: F,
        rows: u64,
        budget: &mut F::Budget,
    ) -> Outcome<Self, F> {
        budget.io(0)?;
        let mut file = File::open(path)?;
        budget.io(0)?;
        let header = format.header(rows);
        if file.metadata()?.len() != run_length::<F>(&header, rows)? {
            return Err(Refusal::Corrupt(F::WRONG_LENGTH).into());
        }
        let mut stored = vec![0; header.as_ref().len()];
        if !stored.is_empty() {
            budget.io(stored.len())?;
            file.read_exact(&mut stored)?;
        }
        if stored != header.as_ref() {
            return Err(Refusal::Corrupt("header").into());
        }
        Ok(Self {
            file,
            format,
            buffer: vec![0; BLOCK],
            at: 0,
            end: 0,
            remaining: rows,
            head: None,
        })
    }
    /// Reads the next row into `head`, checking its codec and its order.
    pub(crate) fn advance(&mut self, budget: &mut F::Budget) -> Outcome<(), F> {
        if self.at == self.end {
            if self.remaining == 0 {
                self.head = None;
                return Ok(());
            }
            let rows = self.remaining.min((BLOCK / F::WIDTH) as u64);
            let bytes = size(rows)? * F::WIDTH;
            budget.io(bytes)?;
            self.file.read_exact(&mut self.buffer[..bytes])?;
            self.remaining -= rows;
            self.at = 0;
            self.end = bytes;
        }
        let row = self
            .format
            .decode(&self.buffer[self.at..self.at + F::WIDTH])
            .map_err(Refusal::Corrupt)?;
        self.at += F::WIDTH;
        if let Some(previous) = self.head {
            match self.format.compare(previous, row, budget)? {
                Ordering::Less => {}
                Ordering::Equal => return Err(Refusal::Duplicate.into()),
                Ordering::Greater => return Err(Refusal::Corrupt(F::WRONG_ORDER).into()),
            }
        }
        self.head = Some(row);
        Ok(())
    }
}

/// An unsorted batch and the sorted runs already written to one directory.
pub(crate) struct ExternalSort<F: RunFormat> {
    directory: PathBuf,
    format: F,
    batch_rows: usize,
    batch: Vec<F::Row>,
    count: u64,
    runs: u64,
}
impl<F: RunFormat> ExternalSort<F> {
    /// Claims an existing directory by creating its lock file.
    pub(crate) fn claim(
        directory: &Path,
        lock: &str,
        format: F,
        batch_rows: u64,
        budget: &mut F::Budget,
    ) -> Outcome<Self, F> {
        budget.io(0)?;
        if !fs::metadata(directory)?.is_dir() {
            return Err(Refusal::Invalid("directory").into());
        }
        budget.io(0)?;
        let claim = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(directory.join(lock))?;
        budget.io(0)?;
        claim.sync_all()?;
        let batch_rows = size(batch_rows)?;
        Ok(Self {
            directory: directory.to_path_buf(),
            format,
            batch_rows,
            batch: Vec::with_capacity(batch_rows),
            count: 0,
            runs: 0,
        })
    }
    /// Rows pushed so far.
    pub(crate) fn count(&self) -> u64 {
        self.count
    }
    fn path(&self, generation: u64, index: u64) -> PathBuf {
        self.directory
            .join(format!("{}-{generation}-{index}.bin", F::STEM))
    }
    /// Adds one row; a full batch becomes a sorted run.
    pub(crate) fn push(&mut self, row: F::Row, budget: &mut F::Budget) -> Outcome<(), F> {
        self.batch.push(row);
        self.count += 1;
        if self.batch.len() == self.batch_rows {
            self.write_run(budget)?;
        }
        Ok(())
    }
    /// Bottom-up merge sort, written out so that every comparison is charged.
    fn sort_batch(&mut self, budget: &mut F::Budget) -> Outcome<(), F> {
        let mut merged = Vec::with_capacity(self.batch.len());
        let mut width = 1;
        while width < self.batch.len() {
            for pair in self.batch.chunks(2 * width) {
                let (mut a, mut b) = pair.split_at(width.min(pair.len()));
                while let ([x, rest_of_a @ ..], [y, rest_of_b @ ..]) = (a, b) {
                    if self.format.compare(*x, *y, budget)? == Ordering::Greater {
                        merged.push(*y);
                        b = rest_of_b;
                    } else {
                        merged.push(*x);
                        a = rest_of_a;
                    }
                }
                merged.extend_from_slice(a);
                merged.extend_from_slice(b);
            }
            std::mem::swap(&mut self.batch, &mut merged);
            merged.clear();
            width *= 2;
        }
        Ok(())
    }
    fn write_run(&mut self, budget: &mut F::Budget) -> Outcome<(), F> {
        if self.batch.is_empty() {
            return Ok(());
        }
        self.sort_batch(budget)?;
        let rows = self.batch.len() as u64;
        let mut writer = Writer::create(&self.path(0, self.runs), self.format, rows, budget)?;
        let mut previous = None;
        for &row in &self.batch {
            self.write_next(&mut writer, &mut previous, row, budget)?;
        }
        writer.finish(rows, budget)?;
        self.runs += 1;
        self.batch.clear();
        Ok(())
    }
    /// Writes one row of an ordered run, refusing a repeat of the previous one.
    fn write_next(
        &self,
        writer: &mut Writer<F>,
        previous: &mut Option<F::Row>,
        row: F::Row,
        budget: &mut F::Budget,
    ) -> Outcome<(), F> {
        if let Some(old) = previous.replace(row) {
            if self.format.compare(old, row, budget)? == Ordering::Equal {
                return Err(Refusal::Duplicate.into());
            }
        }
        writer.row(row, budget)
    }
    /// Merges all `runs` of one generation, `width` rows each, into the next
    /// one and deletes them. Returns the number of merged runs.
    fn merge(
        &self,
        generation: u64,
        width: u64,
        runs: u64,
        budget: &mut F::Budget,
    ) -> Outcome<u64, F> {
        let outputs = runs.div_ceil(FAN_IN);
        for output in 0..outputs {
            let inputs = output * FAN_IN..((output + 1) * FAN_IN).min(runs);
            let mut readers = Vec::new();
            let mut rows = 0;
            for index in inputs.clone() {
                let count = (self.count - width * index).min(width);
                rows += count;
                let path = self.path(generation, index);
                let mut reader = Reader::open(&path, self.format, count, budget)?;
                reader.advance(budget)?;
                readers.push(reader);
            }
            let path = self.path(generation + 1, output);
            let mut writer = Writer::create(&path, self.format, rows, budget)?;
            let mut previous = None;
            while let Some((i, row)) = self.least(&readers, budget)? {
                self.write_next(&mut writer, &mut previous, row, budget)?;
                readers[i].advance(budget)?;
            }
            writer.finish(rows, budget)?;
            drop(readers);
            for index in inputs {
                budget.io(0)?;
                fs::remove_file(self.path(generation, index))?;
            }
        }
        Ok(outputs)
    }
    /// The first reader with the least head row, unless all are exhausted.
    fn least(
        &self,
        readers: &[Reader<F>],
        budget: &mut F::Budget,
    ) -> Outcome<Option<(usize, F::Row)>, F> {
        let mut least = None;
        for (i, reader) in readers.iter().enumerate() {
            let Some(row) = reader.head else { continue };
            least = match least {
                Some((_, old)) if self.format.compare(row, old, budget)? != Ordering::Less => least,
                _ => Some((i, row)),
            };
        }
        Ok(least)
    }
    /// Leaves everything pushed in one sorted run and returns its path. No
    /// file exists there if nothing was pushed.
    pub(crate) fn finish(&mut self, budget: &mut F::Budget) -> Outcome<PathBuf, F> {
        self.write_run(budget)?;
        let (mut generation, mut width, mut runs) = (0, self.batch_rows as u64, self.runs);
        while runs > 1 {
            runs = self.merge(generation, width, runs, budget)?;
            generation += 1;
            width = width.saturating_mul(FAN_IN).min(self.count);
        }
        Ok(self.path(generation, 0))
    }
}
