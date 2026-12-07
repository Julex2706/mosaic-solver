use std::fmt;
use std::ops::Index;
use std::str::FromStr;


// -------------------------------------------------------------------------------------------------
// Cell
// -------------------------------------------------------------------------------------------------

/// The color assigned to a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    /// The cell is black.
    Black,

    /// The cell is white.
    White,
}

/// A single cell in a puzzle grid.
///
/// A cell may contain a numerical hint, a color, both, or neither.
///
/// A hint specifies the number of black cells in the 3×3 window centered
/// on this cell, including the cell itself. Windows are clipped at grid
/// boundaries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    /// The number of black cells required in this cell's 3×3 window.
    ///
    /// `None` indicates that the cell does not contain a hint.
    pub hint: Option<u8>,

    /// The color assigned to this cell.
    ///
    /// `None` indicates that the cell has not yet been decided.
    pub color: Option<Color>,

    /// Whether the hint of this cell is completely resolved.
    ///
    /// A hint is done once every cell in its window has a color. The flag
    /// is only set by deductions that already know this, so no extra
    /// counting is performed. Done hints are skipped by later deductions.
    pub done: bool,
}

impl Cell {
    /// Returns whether this cell has not yet been assigned a color.
    ///
    /// The presence or absence of a hint does not affect the result.
    pub fn is_undecided(&self) -> bool {
        self.color.is_none()
    }
}


// -------------------------------------------------------------------------------------------------
// Cells
// -------------------------------------------------------------------------------------------------

/// A fixed-capacity collection of up to nine grid coordinates.
///
/// Nine is the maximum number of cells in a 3×3 window. Using a fixed-size
/// array avoids allocating a separate vector for every window.
///
/// Only the first `len` elements of `items` contain valid coordinates.
#[derive(Clone, Copy)]
struct Cells {
    items: [(usize, usize); 9],
    len: usize,
}

impl Cells {
    /// Creates an empty coordinate collection.
    fn new() -> Self {
        Self {
            items: [(0, 0); 9],
            len: 0,
        }
    }

    /// Appends a coordinate to the collection.
    ///
    /// # Panics
    ///
    /// Panics if the collection already contains nine coordinates.
    /// This cannot happen when the collection is used for a 3×3 window.
    fn push(&mut self, cell: (usize, usize)) {
        assert!(self.len < self.items.len());

        self.items[self.len] = cell;
        self.len += 1;
    }

    /// Returns the populated portion of the underlying coordinate array.
    fn as_slice(&self) -> &[(usize, usize)] {
        &self.items[..self.len]
    }

    /// Returns the number of stored coordinates as a signed integer.
    ///
    /// A signed count is convenient for constraint calculations involving
    /// subtraction, where intermediate results may be negative.
    fn count(&self) -> isize {
        self.len as isize
    }
}

/// Displays the stored coordinates as a comma-separated list, for example
/// `(0, 1), (1, 1)`.
impl fmt::Display for Cells {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, (x, y)) in self.as_slice().iter().enumerate() {
            if index > 0 {
                write!(f, ", ")?;
            }

            write!(f, "({x}, {y})")?;
        }

        Ok(())
    }
}


// -------------------------------------------------------------------------------------------------
// Window
// -------------------------------------------------------------------------------------------------

/// The remaining constraint associated with a single numerical hint.
///
/// `need` specifies how many additional black cells are required.
/// `open` contains every undecided cell that could still satisfy the hint.
#[derive(Clone, Copy)]
struct Window {
    /// Coordinate of the hint this window belongs to.
    at: (usize, usize),

    /// Number of additional black cells required by the hint.
    need: isize,

    /// Undecided cells within the hint's 3×3 window.
    open: Cells,
}


// -------------------------------------------------------------------------------------------------
// Contradiction
// -------------------------------------------------------------------------------------------------

/// Indicates that the current cell assignments cannot satisfy all hints,
/// and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Contradiction {
    /// The hint at the coordinate already has more black cells in its
    /// window than it permits.
    TooManyBlack((usize, usize)),

    /// The hint at the coordinate requires more additional black cells
    /// than there are undecided cells left in its window.
    TooFewOpen((usize, usize)),

    /// The two hints at the coordinates overlap, and no assignment of
    /// their shared undecided cells can satisfy both.
    IncompatibleOverlap((usize, usize), (usize, usize)),
}

/// Describes the contradiction in a single line of text.
impl fmt::Display for Contradiction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyBlack((x, y)) => write!(
                f,
                "hint at ({x}, {y}) already has more black cells than it permits",
            ),

            Self::TooFewOpen((x, y)) => write!(
                f,
                "hint at ({x}, {y}) needs more black cells than it has undecided cells left",
            ),

            Self::IncompatibleOverlap((ax, ay), (bx, by)) => write!(
                f,
                "hints at ({ax}, {ay}) and ({bx}, {by}) cannot both be satisfied by their shared cells",
            ),
        }
    }
}


// -------------------------------------------------------------------------------------------------
// Worklist
// -------------------------------------------------------------------------------------------------
//
// THE STATE WORD
//
// `Worklist::state` holds one `u32` per grid cell, indexed by `y * width + x`.
// Only the words of cells that contain a hint are ever used. Each word packs
// two unrelated pieces of bookkeeping about the hint at that cell:
//
//     bit 31 ........... 26 | 25     | 24 ........................... 0
//     (unused, always 0)     | QUEUED | FRUITLESS (25 pair bits)
//
// QUEUED (bit 25)
//     The hint is currently waiting in `Worklist::items`. It makes `push`
//     idempotent, so a hint is never queued twice at the same time.
//
// FRUITLESS (bits 0 to 24)
//     One bit per cell of the 5×5 square centered on the hint. Bit `k` is
//     set when the pair (this hint, the hint at offset (dx, dy)) was
//     cross-referenced and produced no deduction, where
//
//         k = (dy + 2) * 5 + (dx + 2),    dx and dy in -2..=2
//
//     which numbers the square row by row, top-left first:
//
//          dx: -2  -1   0  +1  +2
//     dy = -2 |  0   1   2   3   4
//     dy = -1 |  5   6   7   8   9
//     dy =  0 | 10  11  12  13  14      12 is the hint itself and is
//     dy = +1 | 15  16  17  18  19      never set, because a hint is
//     dy = +2 | 20  21  22  23  24      never paired with itself.
//
//     The 5×5 square is exactly the set of hints that can share an
//     undecided cell with this one: two 3×3 windows overlap only when
//     their centers differ by at most 2 in each coordinate.
//
// Pairs are stored on BOTH hints. Seen from the partner, the offset is
// (-dx, -dy), so the partner's bit is
//
//     (-dy + 2) * 5 + (-dx + 2) = 24 - k
//
// Because of this mirrored storage, lookups never need to normalize the
// order of a pair, and `invalidate` can find every partner of a hint by
// reading only the hint's own word.
//
// A remembered pair is forgotten when either hint's window changes, since
// the cross-reference result may then differ. Pairs involving a hint that
// is flagged done are irrelevant, because done hints are skipped by
// every reader of these bits. Their pair bits may still be cleared when
// an unfinished partner is invalidated, but this does not affect correctness.
//
// INVARIANT: bit `k` is set in the word of A for partner B if and only if
// bit `24 - k` is set in the word of B for partner A. Every write below
// keeps both halves in sync.

/// Mask of bits 0 to 24 of a state word: the fruitless-pair bits.
///
/// Used to read or clear all pair bits without touching `QUEUED`.
const FRUITLESS: u32 = (1 << 25) - 1;

/// Bit 25 of a state word: the hint is waiting in the worklist.
const QUEUED: u32 = 1 << 25;

/// A deduplicated collection of hints awaiting the forced-cell rule.
///
/// Coordinates are stored in a `Vec` and removed using `pop`, so hints
/// are processed in last-in, first-out order.
///
/// Each cell owns one `u32` in `state`, which holds the queued flag and the
/// fruitless-pair bits. See "THE STATE WORD" above for the exact layout.
///
/// A single worklist is reused for the whole search. `reset` prepares it
/// for the next search state without allocating.
///
/// The worklist also carries the `debug` flag, which controls whether
/// deductions are traced to standard output.
struct Worklist {
    width: usize,
    debug: bool,
    items: Vec<(usize, usize)>,
    state: Vec<u32>,
}

impl Worklist {
    /// Creates an empty worklist for a grid of the given dimensions.
    fn new(width: usize, height: usize, debug: bool) -> Self {
        Self {
            width,
            debug,
            items: Vec::new(),
            // WRITE (all words): every word starts at 0, meaning "not
            // queued" and "no fruitless pairs".
            state: vec![0; width * height],
        }
    }

    /// Empties the worklist and forgets every remembered pair.
    ///
    /// The allocated capacity is kept.
    fn reset(&mut self) {
        self.items.clear();

        // WRITE (all words): zero both the QUEUED bit and every FRUITLESS
        // bit. A new search state starts with a different grid, so nothing
        // learned about the previous one applies.
        self.state.fill(0);
    }

    /// Returns the bit index of `to` in the state word of `from`.
    ///
    /// This is `k = (dy + 2) * 5 + (dx + 2)` from the layout above, where
    /// `(dx, dy)` is the offset from `from` to `to`.
    ///
    /// The coordinates must differ by at most two in each direction.
    /// The additions come before the subtractions, so the unsigned
    /// arithmetic never underflows: `from.1 <= to.1 + 2` holds whenever the
    /// hints are within distance two.
    fn bit(from: (usize, usize), to: (usize, usize)) -> u32 {
        ((to.1 + 2 - from.1) * 5 + (to.0 + 2 - from.0)) as u32
    }

    /// Adds a hint coordinate unless it is already waiting in the worklist.
    ///
    /// The coordinate must belong to the grid dimensions supplied to `new`.
    fn push(&mut self, (x, y): (usize, usize)) {
        let word = &mut self.state[y * self.width + x];

        // READ (QUEUED): if the hint is already waiting, do nothing.
        if *word & QUEUED == 0 {
            // WRITE (QUEUED = 1): remember that the hint is now waiting.
            // The FRUITLESS bits of the same word are left unchanged.
            *word |= QUEUED;
            self.items.push((x, y));
        }
    }

    /// Removes and returns the most recently added hint.
    ///
    /// The queued flag is cleared, allowing the hint to be added again if
    /// another cell changes its constraint.
    ///
    /// Returns `None` when no hints remain.
    fn pop(&mut self) -> Option<(usize, usize)> {
        let (x, y) = self.items.pop()?;

        // WRITE (QUEUED = 0): the hint is no longer waiting, so a later
        // `push` may queue it again. The FRUITLESS bits are left unchanged.
        self.state[y * self.width + x] &= !QUEUED;

        Some((x, y))
    }

    /// Returns whether the pair was already cross-referenced, in either
    /// order, without producing a deduction since either window last changed.
    fn is_fruitless(&self, a: (usize, usize), b: (usize, usize)) -> bool {
        // READ (FRUITLESS bit for `b`): look only at `a`'s own word. The
        // pair is stored on both hints, so this is the same answer as
        // looking at `b`'s word for `a`.
        self.state[a.1 * self.width + a.0] >> Self::bit(a, b) & 1 != 0
    }

    /// Records that cross-referencing the pair produced no deduction.
    fn mark_fruitless(&mut self, a: (usize, usize), b: (usize, usize)) {
        let bit = Self::bit(a, b);

        // WRITE (FRUITLESS bit `bit` on `a`): `a` remembers that its pair
        // with `b` is fruitless.
        self.state[a.1 * self.width + a.0] |= 1 << bit;

        // WRITE (FRUITLESS bit `24 - bit` on `b`): `b` remembers the same
        // pair from its own point of view, where the offset is mirrored.
        // This keeps the symmetry invariant.
        self.state[b.1 * self.width + b.0] |= 1 << (24 - bit);
    }

    /// Forgets every remembered pair that involves the given hint.
    ///
    /// Pairs are stored on both hints, so the set bits of the hint's own
    /// word name exactly the partners that must be updated. Nothing is
    /// touched when no pair is remembered.
    fn invalidate(&mut self, hint: (usize, usize)) {
        let index = hint.1 * self.width + hint.0;

        // READ (all FRUITLESS bits): the set bits are the partners whose
        // mirrored bit must also be cleared. QUEUED is masked out because
        // it is not a pair bit.
        let mut bits = self.state[index] & FRUITLESS;

        // Nothing remembered for this hint, so no partner has a mirrored
        // bit either (by the symmetry invariant).
        if bits == 0 {
            return;
        }

        // WRITE (all FRUITLESS bits = 0 on `hint`): forget every pair of
        // this hint at once. QUEUED is preserved, since the hint may still
        // be waiting in the worklist.
        self.state[index] &= !FRUITLESS;

        // Visit each set bit, lowest first.
        while bits != 0 {
            // READ: index of the lowest set bit, then clear it from the
            // local copy so the loop advances.
            let bit = bits.trailing_zeros() as usize;
            bits &= bits - 1;

            // Convert the bit index back to the partner's coordinate.
            // `bit % 5` is dx + 2 and `bit / 5` is dy + 2. The addition
            // comes first, so the subtraction cannot underflow. The
            // partner is a real grid cell, because only in-grid pairs are
            // ever marked by `mark_fruitless`.
            let x = hint.0 + bit % 5 - 2;
            let y = hint.1 + bit / 5 - 2;

            // WRITE (FRUITLESS bit `24 - bit` on the partner): clear the
            // partner's mirrored half of the pair. Its other bits and its
            // QUEUED flag are untouched.
            self.state[y * self.width + x] &= !(1 << (24 - bit));
        }
    }
}


// -------------------------------------------------------------------------------------------------
// Grid
// -------------------------------------------------------------------------------------------------

/// A rectangular grid of puzzle cells.
///
/// The cells are stored row by row in a single flat vector, so cloning a
/// grid performs one allocation.
///
/// The grid guarantees that it contains at least one row, that every row
/// contains at least one cell, and that every row has the same width.
///
/// Coordinates throughout this implementation use `(x, y)` ordering,
/// while indexing a grid by row uses `[y][x]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    width: usize,
    height: usize,
    cells: Vec<Cell>,
}

impl Grid {
    /// Constructs a grid from its rows.
    ///
    /// Returns `None` if the collection is empty, contains an empty row,
    /// or contains rows with inconsistent widths.
    ///
    /// A successful construction guarantees that `width` and `height`
    /// are nonzero and that the grid is rectangular.
    pub fn new(rows: Vec<Vec<Cell>>) -> Option<Self> {
        let width = rows.first()?.len();

        if width == 0 {
            return None;
        }

        if rows.iter().any(|row| row.len() != width) {
            return None;
        }

        let height = rows.len();

        Some(Self {
            width,
            height,
            cells: rows.into_iter().flatten().collect(),
        })
    }

    /// Returns an iterator over every coordinate within `radius` of `(x, y)`.
    ///
    /// The resulting region is square, includes its center, and is clipped
    /// to the grid boundaries.
    ///
    /// # Preconditions
    ///
    /// - `width` and `height` must be nonzero.
    /// - `(x, y)` must be a valid coordinate within the grid.
    ///
    /// The returned iterator visits coordinates in row-major order.
    fn around(
        width: usize,
        height: usize,
        x: usize,
        y: usize,
        radius: usize,
    ) -> impl Iterator<Item = (usize, usize)> {
        let xs = x.saturating_sub(radius)
            ..=x.saturating_add(radius).min(width - 1);

        let ys = y.saturating_sub(radius)
            ..=y.saturating_add(radius).min(height - 1);

        ys.flat_map(move |y| {
            xs.clone().map(move |x| (x, y))
        })
    }

    /// Returns the number of columns in the grid.
    fn width(&self) -> usize {
        self.width
    }

    /// Returns the number of rows in the grid.
    fn height(&self) -> usize {
        self.height
    }

    /// Returns an iterator over the rows of the grid.
    pub fn rows(&self) -> impl Iterator<Item = &[Cell]> {
        self.cells.chunks(self.width)
    }

    /// Returns the cell at `(x, y)` without bounds checks beyond those of
    /// the underlying vector.
    ///
    /// The coordinate must belong to the grid.
    fn at(&self, x: usize, y: usize) -> &Cell {
        &self.cells[y * self.width + x]
    }

    /// Prints a description of the current step followed by the colors
    /// (`{grid}`) and the hints (`{grid:#}`) of the grid to standard output.
    ///
    /// Prints nothing unless `debug` is true. The description is only
    /// built when it is going to be printed.
    fn trace(&self, debug: bool, step: impl FnOnce() -> String) {
        if debug {
            println!("{}\n{self}\n\n{self:#}\n", step());
        }
    }

    /// Returns an immutable reference to the cell at `(x, y)`.
    ///
    /// Returns `None` if the coordinate lies outside the grid.
    pub fn get(&self, x: usize, y: usize) -> Option<&Cell> {
        if x < self.width && y < self.height {
            Some(self.at(x, y))
        } else {
            None
        }
    }

    /// Returns a mutable reference to the cell at `(x, y)`.
    ///
    /// Returns `None` if the coordinate lies outside the grid.
    ///
    /// This allows individual cells to be modified without exposing
    /// mutable access to the underlying cell storage.
    pub fn get_mut(&mut self, x: usize, y: usize) -> Option<&mut Cell> {
        if x < self.width && y < self.height {
            Some(&mut self.cells[y * self.width + x])
        } else {
            None
        }
    }

    /// Finds the first undecided cell in row-major order.
    ///
    /// Returns its `(x, y)` coordinate, or `None` if every cell has
    /// already been assigned a color.
    pub fn find_undecided(&self) -> Option<(usize, usize)> {
        self.cells
            .iter()
            .position(Cell::is_undecided)
            .map(|index| (index % self.width, index / self.width))
    }

    /// Flags the hint at the coordinate as completely resolved.
    ///
    /// This performs no verification. Callers must already know that
    /// every cell in the hint's window has a color.
    fn finish(&mut self, (x, y): (usize, usize)) {
        self.cells[y * self.width + x].done = true;
    }

    /// Constructs the remaining constraint for the hint at `(x, y)`.
    ///
    /// The constraint includes the center cell and every valid cell
    /// within radius one of it.
    ///
    /// Already-black cells decrease the remaining requirement.
    /// Already-white cells contribute nothing.
    /// Undecided cells are collected in `open`.
    ///
    /// Returns `None` if the coordinate does not contain a hint.
    fn window(&self, x: usize, y: usize) -> Option<Window> {
        let hint = self.at(x, y).hint?;

        let mut window = Window {
            at: (x, y),
            need: isize::from(hint),
            open: Cells::new(),
        };

        for (nx, ny) in Self::around(self.width, self.height, x, y, 1) {
            match self.at(nx, ny).color {
                Some(Color::Black) => window.need -= 1,
                Some(Color::White) => {}
                None => window.open.push((nx, ny)),
            }
        }

        Some(window)
    }

    /// Adds every hint in the grid to the worklist.
    ///
    /// This is used to initialize constraint propagation for a new
    /// search state, before any deductions have been performed.
    fn queue_hints(&self, worklist: &mut Worklist) {
        for (index, cell) in self.cells.iter().enumerate() {
            if cell.hint.is_some() {
                // Sets the QUEUED bit of the hint's state word.
                worklist.push((index % self.width, index / self.width));
            }
        }
    }

    /// Assigns a color to every supplied cell and queues affected hints.
    ///
    /// Every hint whose 3×3 window contains a changed cell is added
    /// to the worklist, since its remaining constraint may have changed.
    /// Any remembered fruitless cross-reference involving such a hint is
    /// also forgotten, since its result may now differ.
    ///
    /// Hints that are already done are not queued again.
    ///
    /// Only undecided cells should be supplied. The function assumes
    /// that every coordinate belongs to the grid.
    fn paint(
        &mut self,
        cells: &[(usize, usize)],
        color: Color,
        worklist: &mut Worklist,
    ) {
        debug_assert!(
            cells.iter().all(|&(x, y)| self.at(x, y).color.is_none()),
            "paint must only receive undecided cells",
        );

        for &(x, y) in cells {
            self.cells[y * self.width + x].color = Some(color);

            for (nx, ny) in Self::around(self.width, self.height, x, y, 1) {
                let neighbor = self.at(nx, ny);

                if neighbor.hint.is_some() && !neighbor.done {
                    // Sets the QUEUED bit of the neighbor's state word,
                    // unless it is already set.
                    worklist.push((nx, ny));

                    // Clears all FRUITLESS bits of the neighbor, and the
                    // mirrored bit on each of its partners. The neighbor's
                    // window just changed, so old results no longer hold.
                    worklist.invalidate((nx, ny));
                }
            }
        }
    }

    /// Applies the forced-cell rule to the hint at `(x, y)`.
    ///
    /// A hint determines every remaining cell's color when either:
    ///
    /// - It needs no additional black cells, making every open cell white.
    /// - It needs as many black cells as there are open cells, making
    ///   every open cell black.
    ///
    /// In both cases every cell of the window ends up colored, so the
    /// hint is flagged as done. A hint found with no open cells left is
    /// flagged as well, since the checks below have already confirmed
    /// that it is satisfied. Hints already flagged are skipped.
    ///
    /// Every deduction is traced to standard output when the worklist's
    /// `debug` flag is set.
    ///
    /// Returns `Ok(true)` if any cells were colored.
    /// Returns `Ok(false)` if no deduction could be made.
    /// Returns `Err(Contradiction)` if the hint cannot be satisfied.
    fn forced(
        &mut self,
        x: usize,
        y: usize,
        worklist: &mut Worklist,
    ) -> Result<bool, Contradiction> {
        if self.at(x, y).done {
            return Ok(false);
        }

        let Some(window) = self.window(x, y) else {
            return Ok(false);
        };

        let open = window.open.count();

        // More black cells are already present than the hint permits.
        if window.need < 0 {
            return Err(Contradiction::TooManyBlack(window.at));
        }

        // The hint requires more black cells than can still be supplied.
        if window.need > open {
            return Err(Contradiction::TooFewOpen(window.at));
        }

        // No undecided cells remain and the hint is satisfied, since
        // `need` is zero here.
        if open == 0 {
            self.finish(window.at);
            return Ok(false);
        }

        // Both colors are still possible for individual cells.
        if window.need != 0 && window.need != open {
            return Ok(false);
        }

        let color = if window.need == 0 {
            Color::White
        } else {
            Color::Black
        };

        self.paint(window.open.as_slice(), color, worklist);

        // Every cell of the window is now colored.
        self.finish(window.at);

        self.trace(worklist.debug, || {
            format!(
                "Forced: hint at ({x}, {y}) forces {color:?}: {}",
                window.open,
            )
        });

        Ok(true)
    }

    /// Cross-references two overlapping hint constraints.
    ///
    /// The undecided cells belonging to the two windows are partitioned
    /// into three disjoint groups:
    ///
    /// - `shared`: cells belonging to both windows.
    /// - `only_a`: cells belonging exclusively to the first window.
    /// - `only_b`: cells belonging exclusively to the second window.
    ///
    /// Each hint's remaining requirement must be supplied by its shared
    /// cells and its own exclusive cells.
    ///
    /// Bounds on the number of black cells in the shared group therefore
    /// imply corresponding bounds on both exclusive groups.
    ///
    /// A group whose maximum black count is zero must be entirely white.
    /// A group whose minimum black count equals its capacity must be
    /// entirely black.
    ///
    /// A hint is flagged as done when every group making up its window
    /// was colored by this deduction. The first window consists of
    /// `shared` and `only_a`, the second of `shared` and `only_b`.
    ///
    /// Every deduction is traced to standard output when the worklist's
    /// `debug` flag is set.
    ///
    /// Returns `Ok(true)` if any cells were colored.
    /// Returns `Ok(false)` if no deduction could be made.
    /// Returns `Err(Contradiction)` if the constraints are incompatible.
    fn cross(
        &mut self,
        a: Window,
        b: Window,
        worklist: &mut Worklist,
    ) -> Result<bool, Contradiction> {
        let mut shared = Cells::new();
        let mut only_a = Cells::new();
        let mut only_b = Cells::new();

        // Partition the first window into shared and exclusive cells.
        for &cell in a.open.as_slice() {
            if b.open.as_slice().contains(&cell) {
                shared.push(cell);
            } else {
                only_a.push(cell);
            }
        }

        // Collect the cells belonging exclusively to the second window.
        for &cell in b.open.as_slice() {
            if !a.open.as_slice().contains(&cell) {
                only_b.push(cell);
            }
        }

        // Without shared undecided cells, the two constraints cannot
        // provide additional information about each other.
        if shared.len == 0 {
            return Ok(false);
        }

        // The shared group must provide enough black cells to compensate
        // for the maximum possible contribution of each exclusive group.
        //
        // It cannot contain fewer than zero black cells.
        let lowest = (a.need - only_a.count())
            .max(b.need - only_b.count())
            .max(0);

        // The shared group cannot provide more black cells than either
        // hint requires or than the group can physically contain.
        let highest = a.need
            .min(b.need)
            .min(shared.count());

        // No shared-cell assignment can satisfy both constraints.
        if lowest > highest {
            return Err(Contradiction::IncompatibleOverlap(a.at, b.at));
        }

        // Derive the minimum and maximum possible black counts for each
        // of the three disjoint groups.
        //
        // For the exclusive groups, the bounds follow from:
        //
        //     only_a = a.need - shared
        //     only_b = b.need - shared
        //
        // The minimum and maximum values are reversed when subtracting
        // the shared group's bounds.
        let mut changed = false;

        // Which of `shared`, `only_a` and `only_b` were colored.
        let mut painted = [false; 3];

        for (index, (name, cells, min, max)) in [
            ("shared", shared, lowest, highest),
            ("only first", only_a, a.need - highest, a.need - lowest),
            ("only second", only_b, b.need - highest, b.need - lowest),
        ]
        .into_iter()
        .enumerate()
        {
            if cells.len == 0 {
                continue;
            }

            // The group cannot contain any black cells.
            let color = if max == 0 {
                Color::White
            }
            // Every cell in the group must be black.
            else if min == cells.count() {
                Color::Black
            } else {
                continue;
            };

            // Colors the group, queues the affected hints (QUEUED bit)
            // and forgets their fruitless pairs (FRUITLESS bits).
            self.paint(cells.as_slice(), color, worklist);
            changed = true;
            painted[index] = true;

            self.trace(worklist.debug, || {
                format!(
                    "Cross: hints at {:?} and {:?} force their {name} cells to {color:?}: {cells}",
                    a.at, b.at,
                )
            });
        }

        // A hint is done when each non-empty group in its window was
        // colored. The shared group is never empty at this point.
        if painted[0] && (only_a.len == 0 || painted[1]) {
            self.finish(a.at);
        }

        if painted[0] && (only_b.len == 0 || painted[2]) {
            self.finish(b.at);
        }

        Ok(changed)
    }

    /// Searches every hint for the first available cross-reference
    /// deduction.
    ///
    /// Hints are visited in row-major order. For each hint, every other
    /// hint within radius two is considered, since two 3×3 windows can
    /// only overlap when their centers differ by at most two cells in
    /// either coordinate.
    ///
    /// Hints that are flagged as done are skipped on both sides of the
    /// pair, since they have no undecided cells left to share.
    ///
    /// A pair that was already cross-referenced without a deduction, in
    /// either order, is skipped until one of its windows changes. A pair
    /// that fails here is remembered in the worklist.
    ///
    /// The search stops at the first deduction, because the newly colored
    /// cells queue hints for the forced-cell rule, which takes priority.
    ///
    /// Returns `Ok(true)` if any cells were colored.
    /// Returns `Ok(false)` if no pair produced a deduction.
    /// Returns `Err(Contradiction)` if two constraints are incompatible.
    fn cross_all(
        &mut self,
        worklist: &mut Worklist,
    ) -> Result<bool, Contradiction> {
        for y in 0..self.height {
            for x in 0..self.width {
                if self.at(x, y).done {
                    continue;
                }

                let Some(a) = self.window(x, y) else {
                    continue;
                };

                for (nx, ny) in
                    Self::around(self.width, self.height, x, y, 2)
                {
                    if (nx, ny) == (x, y) || self.at(nx, ny).done {
                        continue;
                    }

                    // Reads the FRUITLESS bit of this pair from the state
                    // word of the hint at (x, y).
                    if worklist.is_fruitless((x, y), (nx, ny)) {
                        continue;
                    }

                    let Some(b) = self.window(nx, ny) else {
                        continue;
                    };

                    if self.cross(a, b, worklist)? {
                        return Ok(true);
                    }

                    // Sets the FRUITLESS bit of this pair on both hints'
                    // state words, so it is skipped until either window
                    // changes.
                    worklist.mark_fruitless((x, y), (nx, ny));
                }
            }
        }

        Ok(false)
    }

    /// Runs constraint propagation until no more deductions can be made.
    ///
    /// Propagation alternates between two phases:
    ///
    /// 1. The worklist is drained, applying only the forced-cell rule to
    ///    every queued hint.
    /// 2. Once no forced deduction remains, the cross-reference rule is
    ///    tried across all hints. If it colors any cells, the affected
    ///    hints are queued and propagation returns to phase 1.
    ///
    /// Cross-referencing therefore never runs while a forced deduction
    /// is still available.
    ///
    /// Returns `Ok(())` when propagation finishes without contradiction.
    /// Returns `Err(Contradiction)` when the current assignments are
    /// impossible.
    fn propagate(
        &mut self,
        worklist: &mut Worklist,
    ) -> Result<(), Contradiction> {
        loop {
            // Each `pop` clears the QUEUED bit of the hint it returns.
            while let Some((x, y)) = worklist.pop() {
                self.forced(x, y, worklist)?;
            }

            if !self.cross_all(worklist)? {
                return Ok(());
            }
        }
    }

    /// Selects an undecided cell for the next search branch.
    ///
    /// The solver prefers a cell belonging to the hint with the fewest
    /// undecided cells. This is the minimum-remaining-values heuristic:
    /// branching near the most constrained hint may expose contradictions
    /// earlier and reduce unnecessary search.
    ///
    /// Hints flagged as done are skipped, since they have no undecided
    /// cells.
    ///
    /// If no unresolved hint contains an undecided cell, the first
    /// undecided cell anywhere in the grid is selected instead.
    ///
    /// Returns `None` when every cell has been assigned a color.
    fn branch_cell(&self) -> Option<(usize, usize)> {
        let mut best: Option<((usize, usize), usize)> = None;

        for y in 0..self.height {
            for x in 0..self.width {
                if self.at(x, y).done {
                    continue;
                }

                let Some(window) = self.window(x, y) else {
                    continue;
                };

                let open = window.open.len;

                if open > 0 && best.map_or(true, |(_, fewest)| open < fewest) {
                    best = Some((window.open.as_slice()[0], open));
                }
            }
        }

        best.map(|(cell, _)| cell)
            .or_else(|| self.find_undecided())
    }
}


// -------------------------------------------------------------------------------------------------
// Grid indexing
// -------------------------------------------------------------------------------------------------

/// Provides read-only access to the rows of the grid, so that `grid[y][x]`
/// is the cell at `(x, y)`.
///
/// Mutable indexing is intentionally not implemented, since exposing the
/// underlying storage mutably would allow callers to invalidate the
/// grid's rectangularity and nonempty-dimension invariants.
impl Index<usize> for Grid {
    type Output = [Cell];

    fn index(&self, y: usize) -> &[Cell] {
        &self.cells[y * self.width..(y + 1) * self.width]
    }
}


// -------------------------------------------------------------------------------------------------
// Parsing
// -------------------------------------------------------------------------------------------------

/// Parses a rectangular grid from a textual representation.
///
/// Each non-whitespace character must be either:
///
/// - A digit from `0` through `9`, representing a numerical hint.
/// - `?`, representing a cell without a hint.
///
/// All cells initially have an undecided color, and no hint is done.
///
/// Whitespace is ignored, except that newline characters terminate rows.
/// Empty lines are skipped.
///
/// # Errors
///
/// Returns an error if the input contains an unsupported character or
/// does not describe a nonempty rectangular grid.
impl FromStr for Grid {
    type Err = &'static str;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let mut rows = Vec::new();
        let mut row = Vec::new();

        for character in input.chars() {
            if character == '\n' {
                if !row.is_empty() {
                    rows.push(std::mem::take(&mut row));
                }

                continue;
            }

            if character.is_whitespace() {
                continue;
            }

            let hint = match character {
                '0'..='9' => Some(character as u8 - b'0'),
                '?' => None,
                _ => return Err("Invalid character"),
            };

            row.push(Cell {
                hint,
                color: None,
                done: false,
            });
        }

        // Preserve the final row when the input does not end in a newline.
        if !row.is_empty() {
            rows.push(row);
        }

        Grid::new(rows).ok_or("Invalid grid dimensions")
    }
}


// -------------------------------------------------------------------------------------------------
// Formatting
// -------------------------------------------------------------------------------------------------

/// Displays the grid.
///
/// With `{grid}`, the current colors are shown: black cells are
/// represented by `X`, white cells by `O`, and undecided cells by `?`.
///
/// With the alternate flag, `{grid:#}`, the numerical hints are shown
/// instead: a digit for a cell with a hint and `?` for a cell without one.
impl fmt::Display for Grid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (y, row) in self.rows().enumerate() {
            if y > 0 {
                writeln!(f)?;
            }

            for cell in row {
                if f.alternate() {
                    match cell.hint {
                        Some(hint) => write!(f, "{hint}")?,
                        None => write!(f, "?")?,
                    }
                } else {
                    let character = match cell.color {
                        Some(Color::Black) => 'X',
                        Some(Color::White) => 'O',
                        None => '?',
                    };

                    write!(f, "{character}")?;
                }
            }
        }

        Ok(())
    }
}


// -------------------------------------------------------------------------------------------------
// Solutions
// -------------------------------------------------------------------------------------------------

/// A lazy iterator over all valid solutions of a puzzle.
///
/// Each search state consists of a grid and an optional cell assignment
/// that must be applied before constraint propagation begins.
///
/// The iterator uses depth-first search with backtracking. Constraint
/// propagation is performed before every branching decision.
///
/// Solutions are produced one at a time. No subsequent solution is
/// searched for until the caller requests another item.
///
/// A single worklist is allocated for the whole search and reset for
/// every search state.
///
/// When the worklist's `debug` flag is true, every step of the search is
/// traced to standard output.
pub struct Solutions {
    stack: Vec<(Grid, Option<(usize, usize, Color)>)>,
    worklist: Worklist,
}

impl Solutions {
    /// Creates a search that starts from the supplied grid.
    ///
    /// The search performs no work until the iterator is consumed.
    fn new(initial_grid: Grid, debug: bool) -> Self {
        let worklist =
            Worklist::new(initial_grid.width(), initial_grid.height(), debug);

        Self {
            stack: vec![(initial_grid, None)],
            worklist,
        }
    }
}

impl Iterator for Solutions {
    type Item = Grid;

    /// Searches for and returns the next valid solution.
    ///
    /// Pending search states are processed in last-in, first-out order.
    /// Contradictory states are discarded. When propagation cannot
    /// determine every cell, the solver branches on one undecided cell,
    /// exploring both possible colors.
    ///
    /// Returns `None` when every possible search branch has been exhausted.
    fn next(&mut self) -> Option<Grid> {
        while let Some((mut grid, guess)) = self.stack.pop() {
            let debug = self.worklist.debug;

            // Zeroes every state word, so no QUEUED or FRUITLESS bit
            // survives from the previous search state.
            self.worklist.reset();

            match guess {
                Some((x, y, color)) => {
                    grid.paint(&[(x, y)], color, &mut self.worklist);
                    grid.trace(debug, || {
                        format!("Guess: ({x}, {y}) is {color:?}")
                    });
                }

                None => {
                    grid.queue_hints(&mut self.worklist);
                    grid.trace(debug, || "Initial grid".to_string());
                }
            }

            // Discard this branch if its assignments cannot satisfy
            // all remaining hint constraints.
            if let Err(contradiction) = grid.propagate(&mut self.worklist) {
                grid.trace(debug, || {
                    format!("Contradiction: {contradiction}; backtracking")
                });
                continue;
            }

            // If no undecided cell remains, every hint is satisfied
            // and the current grid is a complete solution.
            let Some((x, y)) = grid.branch_cell() else {
                grid.trace(debug, || "Solution found".to_string());
                return Some(grid);
            };

            // Create both possible assignments for the selected cell.
            //
            // The white branch is pushed last and therefore explored first.
            // The black branch remains on the stack for later exploration.
            self.stack.push((
                grid.clone(),
                Some((x, y, Color::Black)),
            ));

            self.stack.push((
                grid,
                Some((x, y, Color::White)),
            ));
        }

        None
    }
}


// -------------------------------------------------------------------------------------------------
// Solver entry point
// -------------------------------------------------------------------------------------------------

impl Grid {
    /// Creates a lazy iterator over every valid solution of this grid.
    ///
    /// Constraint propagation is attempted before any guessing takes place.
    /// If propagation cannot determine every cell, the solver branches on an
    /// undecided cell and explores both possible colors.
    ///
    /// When `debug` is true, every step of the search is traced to
    /// standard output, showing both the colors and the hints of the grid.
    /// With `debug` false, no trace text is built or printed.
    ///
    /// The returned iterator performs no search until it is consumed.
    ///
    /// Use `.next()` to obtain the first solution, `.take(n)` to obtain at
    /// most `n` solutions, or `.collect()` to enumerate every solution.
    ///
    /// Calling `.take(2)` is sufficient to determine whether a puzzle has
    /// multiple solutions, provided the iterator is consumed until it either
    /// produces two solutions or is exhausted.
    pub fn solve(self, debug: bool) -> Solutions {
        Solutions::new(self, debug)
    }
}


// -------------------------------------------------------------------------------------------------
// Example
// -------------------------------------------------------------------------------------------------

fn main() {
    let input = "
        ????3
        44???
        ??11?
        ?????
        45??2
    ";

    let grid: Grid = input.parse().unwrap();
    let solutions: Vec<Grid> = grid.solve(true).collect();

    println!(
        "{} solution{}\n",
        solutions.len(),
        if solutions.len() == 1 { "" } else { "s" },
    );

    for solution in solutions {
        println!("{solution}\n\n{solution:#}\n");
    }
}
