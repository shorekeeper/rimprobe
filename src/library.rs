//! Data set library: the loaded sets, their import and the widgets that show
//! them.
//!
//! The library owns the reading convention. A set keeps the convention it was
//! written in, and every value that leaves the library is read in the
//! convention of the library, so the table and later computations agree with
//! each other whatever the files used.
//!
//! The table declares only the rows inside its scrolled view. Cell texts are
//! formatted for those rows on each frame; the count is bounded by the height
//! of the window, not by the size of the set.

use std::path::Path;
use std::sync::Arc;

use crate::calc::complex::Complex;
use crate::calc::dimension::Dimension;
use crate::calc::eval::{SharedTables, Tables};
use crate::calc::unit;
use crate::calc::format::{number, Notation};
use crate::calc::value::Value;
use crate::config::ini::Ini;
use crate::config::ConfigEnum;
use crate::data::compare::{self, Cell, Comparison, Tolerance};
use crate::data::{Column, Convention, Dataset};
use crate::gui::layout::{Edges, Style};
use crate::gui::{Frame, TextAlign};
use crate::render::Color;

/// Name of the scrolling comparison container.
const COMPARE: &str = "compare";

/// Most lines a summary of columns shows at a time. A set with more columns
/// scrolls its summary.
const SUMMARY_ROWS: usize = 5;

/// Captions of what a comparison cell can show, in the order of the stored
/// index.
const CELL_MODES: [&str; 3] = ["Deviation", "Phase", "Share of tolerance"];

/// Text colour of a value that is not finite; see the error colour of the
/// console.
const NOT_FINITE: Color = Color::hex(0xE5775A);

/// What the values of one column span. Values that are not finite are
/// counted and take no part in the stretch.
struct ColumnStats {
    /// A value of the column has an imaginary part.
    complex: bool,
    /// Least and greatest value of a real column, least and greatest modulus
    /// of a complex one, in the coherent SI unit of the column. `low` is
    /// above `high` when no value is finite.
    low: f64,
    high: f64,
    /// Values that are not finite.
    invalid: usize,
}

impl ColumnStats {
    fn of(column: &Column) -> ColumnStats {
        let (mut complex, mut invalid) = (false, 0usize);
        let mut real = (f64::INFINITY, f64::NEG_INFINITY);
        let mut modulus = (f64::INFINITY, f64::NEG_INFINITY);
        for z in &column.values {
            if !z.is_finite() {
                invalid += 1;
                continue;
            }
            complex |= z.im != 0.0;
            real = (real.0.min(z.re), real.1.max(z.re));
            let size = z.abs();
            modulus = (modulus.0.min(size), modulus.1.max(size));
        }
        let (low, high) = if complex { modulus } else { real };
        ColumnStats { complex, low, high, invalid }
    }
}

/// One column of a comparison at its worst.
struct ColumnVerdict {
    /// Zero based row of the cell with the largest ratio; the first one on a
    /// tie.
    worst: usize,
    /// Cells of the column beyond the tolerance, and cells judged absolutely.
    failing: usize,
    absolute: usize,
}

/// Summaries of a comparison, taken once when it is computed.
#[derive(Default)]
struct Digest {
    /// One verdict for every column, in order.
    columns: Vec<ColumnVerdict>,
    /// Zero based rows that hold a cell beyond the tolerance, ascending.
    failing_rows: Vec<usize>,
}

impl Digest {
    fn of(comparison: &Comparison) -> Digest {
        let width = comparison.columns;
        let mut columns: Vec<ColumnVerdict> =
            (0..width).map(|_| ColumnVerdict { worst: 0, failing: 0, absolute: 0 }).collect();
        let mut largest = vec![f64::NEG_INFINITY; width];
        let mut failing_rows = Vec::new();
        for (row, cells) in comparison.cells.chunks_exact(width.max(1)).enumerate() {
            let mut failed = false;
            for (k, cell) in cells.iter().enumerate() {
                if cell.ratio > largest[k] {
                    (largest[k], columns[k].worst) = (cell.ratio, row);
                }
                columns[k].failing += (cell.ratio > 1.0) as usize;
                columns[k].absolute += cell.absolute as usize;
                failed |= cell.ratio > 1.0;
            }
            if failed {
                failing_rows.push(row);
            }
        }
        Digest { columns, failing_rows }
    }
}

/// Everything a cached comparison depends on. The generation counts changes
/// to the list of sets, which the two indices alone would not show.
#[derive(Debug, Clone, Copy, PartialEq)]
struct CompareKey {
    selected: usize,
    reference: usize,
    generation: u32,
    relative: u32,
    absolute: u64,
    reading: Convention,
    written: (Convention, Convention),
}

/// Section of the settings file that holds the reading convention.
const SECTION: &str = "data";

/// Name of the scrolling table container.
const TABLE: &str = "table";

/// Largest file read by an import. The text is parsed on the thread that
/// draws, so the bound is also a bound on how long a drop can stall a frame.
const MAX_FILE_BYTES: u64 = 64 << 20;

/// Longest set name taken from a file name, in characters.
const MAX_NAME: usize = 24;

/// Outcome of an import as one line for the operator.
pub type Report = Result<String, String>;

impl ConfigEnum for Convention {
    fn variants() -> &'static [&'static str] {
        &["physics", "engineering"]
    }

    fn to_config(&self) -> &'static str {
        match self {
            Convention::Physics => "physics",
            Convention::Engineering => "engineering",
        }
    }

    fn from_config(value: &str) -> Option<Convention> {
        match value {
            "physics" => Some(Convention::Physics),
            "engineering" => Some(Convention::Engineering),
            _ => None,
        }
    }
}

pub struct Library {
    /// A set is shared with the snapshots taken while it was loaded, so a
    /// snapshot costs one reference for every set.
    sets: Vec<Arc<Dataset>>,
    /// Index of the set the table and the panel show.
    selected: usize,
    /// Convention values are read in, and the one a new import is taken to be
    /// written in.
    convention: Convention,
    /// Clipboard imports so far, for numbering their names.
    pasted: u32,
    /// Index of the set the selected one is compared against.
    reference: usize,
    /// Relative tolerance of a comparison in percent.
    relative: f32,
    /// Absolute tolerance of a comparison, and the text it was typed as. The
    /// number follows the text whenever the text reads as one.
    absolute: f64,
    absolute_text: String,
    /// Incremented whenever a set is added or removed.
    generation: u32,
    /// Counts the edits of the panel after which a value may leave the
    /// library differently: a change of the reading convention or of the
    /// convention a set is stored in, and the removal of a set.
    edits: u64,
    /// Latest comparison and the inputs it was computed from.
    cache: Option<(CompareKey, Result<Comparison, String>)>,
    /// Summaries of that comparison; empty when it failed or there is none.
    digest: Digest,
    /// Column statistics of the selected set and what they were taken for:
    /// the index of the set and the generation of the list.
    stats: Option<((usize, u32), Vec<ColumnStats>)>,
    /// The comparison table lists the failing rows alone.
    only_failing: bool,
    /// Index into `CELL_MODES` of what a comparison cell shows.
    cell_mode: usize,
    /// One based row the comparison view shows cell by cell.
    inspect: u32,
    /// Zero based row the comparison table scrolls to when it is declared
    /// next.
    jump: Option<usize>,
}

impl Library {
    pub fn new(ini: &Ini) -> Library {
        let absolute_text = ini.get_string(SECTION, "tolerance_absolute", "1e-9");
        Library {
            sets: Vec::new(),
            selected: 0,
            convention: ini.get_enum(SECTION, "time_convention", Convention::Engineering),
            pasted: 0,
            reference: 0,
            relative: ini.get_f32_clamped(SECTION, "tolerance_percent", 1.0, 0.01, 20.0),
            absolute: parse_tolerance(&absolute_text).unwrap_or(1.0e-9),
            absolute_text,
            generation: 0,
            edits: 0,
            cache: None,
            digest: Digest::default(),
            stats: None,
            only_failing: ini.get_bool(SECTION, "compare_failing_only", false),
            cell_mode: ini.get_usize(SECTION, "compare_cells", 0).min(CELL_MODES.len() - 1),
            inspect: 1,
            jump: None,
        }
    }

    pub fn store(&self, ini: &mut Ini) {
        ini.set_enum(SECTION, "time_convention", self.convention);
        ini.set_f32(SECTION, "tolerance_percent", self.relative);
        ini.set_string(SECTION, "tolerance_absolute", &format!("{:e}", self.absolute));
        ini.set_bool(SECTION, "compare_failing_only", self.only_failing);
        ini.set_usize(SECTION, "compare_cells", self.cell_mode);
    }

    /// Set the table and the panel show, when one is loaded.
    pub fn selected(&self) -> Option<&Dataset> {
        self.sets.get(self.selected).map(|set| &**set)
    }

    /// Convention values leave the library in.
    pub fn convention(&self) -> Convention {
        self.convention
    }

    /// Count of the panel edits after which an expression that reads a
    /// data set may evaluate differently. Imports are not counted here;
    /// their reports reach the caller on their own.
    pub fn edits(&self) -> u64 {
        self.edits
    }

    /// Imports a file as a new set named after it.
    pub fn import_file(&mut self, path: &Path) -> Report {
        let shown = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let size = std::fs::metadata(path).map_err(|error| format!("{}: {}", shown, error))?.len();
        if size > MAX_FILE_BYTES {
            return Err(format!("{}: files above {} MiB are not imported", shown, MAX_FILE_BYTES >> 20));
        }
        let bytes = std::fs::read(path).map_err(|error| format!("{}: {}", shown, error))?;
        let stem = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        self.import_text(&String::from_utf8_lossy(&bytes), path.display().to_string(), &stem)
    }

    fn import_clipboard(&mut self, frame: &Frame<'_>) -> Report {
        let text = frame.ui.clipboard_text().ok_or("the clipboard holds no text")?;
        self.pasted += 1;
        let stem = format!("clip{}", self.pasted);
        self.import_text(&text, "clipboard".to_string(), &stem)
    }

    /// Parses a text into a new set and selects it.
    fn import_text(&mut self, text: &str, origin: String, stem: &str) -> Report {
        let shown = last_component(&origin).to_string();
        let name = self.free_name(stem);
        let set = Dataset::import(name, text, origin, self.convention)
            .map_err(|error| format!("{}: {}", shown, error))?;

        let summary = format!(
            "{} imported as {}: {} rows, {} columns",
            shown,
            set.name,
            set.rows(),
            set.columns().len()
        );
        self.sets.push(Arc::new(set));
        self.selected = self.sets.len() - 1;
        self.generation = self.generation.wrapping_add(1);
        Ok(summary)
    }

    /// Set name derived from a file stem: an identifier no loaded set uses.
    fn free_name(&self, stem: &str) -> String {
        let keep = |c: char| if c.is_alphanumeric() || c == '_' { c } else { '_' };
        let mut base: String = stem.chars().take(MAX_NAME).map(keep).collect();
        if !base.starts_with(|c: char| c.is_alphabetic() || c == '_') {
            base.insert(0, 'd');
        }

        let (mut name, mut number) = (base.clone(), 1);
        while self.sets.iter().any(|set| set.name == name) {
            number += 1;
            name = format!("{}_{}", base, number);
        }
        name
    }

    /// Declares the side panel group. Returns the outcome of an import the
    /// operator started from it.
    pub fn panel(&mut self, frame: &mut Frame<'_>) -> Option<Report> {
        let (mut report, mut remove) = (None, false);

        if frame.begin_group("DATA") {
            let mut reading = self.convention as usize;
            if frame.combo("Time convention", &mut reading, &Convention::LABELS) {
                self.convention = Convention::from_index(reading);
                self.edits += 1;
            }
            if frame.button("Import clipboard") {
                report = Some(self.import_clipboard(frame));
            }

            if self.sets.is_empty() {
                frame.hint("Drop a table, a log or a Touchstone file onto the window to import it.");
            } else {
                self.selected = self.selected.min(self.sets.len() - 1);
                let names: Vec<&str> = self.sets.iter().map(|set| set.name.as_str()).collect();
                frame.combo("Set", &mut self.selected, &names);
                self.reference = self.reference.min(names.len() - 1);
                frame.combo("Reference", &mut self.reference, &names);
                frame.slider("Tolerance", &mut self.relative, 0.01, 20.0, 2, "%");
                if frame.text_edit("Absolute tol.", &mut self.absolute_text) {
                    if let Some(absolute) = parse_tolerance(&self.absolute_text) {
                        self.absolute = absolute;
                    }
                }

                let set = &self.sets[self.selected];
                frame.readout("Source", last_component(&set.source.origin));
                frame.readout("Hash", &format!("{:016x}", set.source.hash));
                frame.readout("Size", &format!("{} x {}", set.rows(), set.columns().len()));

                let mut written = set.convention as usize;
                if frame.combo("Stored as", &mut written, &Convention::LABELS) {
                    // A snapshot may still hold the set, which is then
                    // copied; the snapshot keeps the set as it was.
                    Arc::make_mut(&mut self.sets[self.selected]).convention = Convention::from_index(written);
                    self.edits += 1;
                }
                remove = frame.button("Remove set");
            }
        }
        frame.end_group();

        if remove {
            self.sets.remove(self.selected);
            self.selected = self.selected.saturating_sub(1);
            self.reference = self.reference.min(self.sets.len().saturating_sub(1));
            self.generation = self.generation.wrapping_add(1);
            self.edits += 1;
        }
        report
    }

    /// Declares the comparison of the selected set against the reference,
    /// filling the container it is called in.
    ///
    /// The comparison is computed when one of its inputs changes and kept
    /// otherwise; a frame only formats the rows inside the scrolled view.
    pub fn comparison(&mut self, frame: &mut Frame<'_>, notation: &Notation) {
        let pad = frame.ui.m(frame.ui.theme.padding);
        let note = |frame: &mut Frame<'_>, text: &str| {
            frame.begin(Style::column().grow(1.0).shrink(1.0).padding(pad));
            frame.label_dim(text);
            frame.end();
        };
        if self.sets.is_empty() {
            note(frame, "Load two data sets, then choose the reference in the DATA group.");
            return;
        }

        self.selected = self.selected.min(self.sets.len() - 1);
        self.reference = self.reference.min(self.sets.len() - 1);
        let (set, reference) = (&*self.sets[self.selected], &*self.sets[self.reference]);
        let key = CompareKey {
            selected: self.selected,
            reference: self.reference,
            generation: self.generation,
            relative: self.relative.to_bits(),
            absolute: self.absolute.to_bits(),
            reading: self.convention,
            written: (set.convention, reference.convention),
        };
        if self.cache.as_ref().map_or(true, |(known, _)| *known != key) {
            let tolerance =
                Tolerance { relative_percent: self.relative as f64, absolute: self.absolute };
            let result = compare::compare(set, reference, self.convention, tolerance);
            self.digest = result.as_ref().map(Digest::of).unwrap_or_default();
            self.cache = Some((key, result));
        }
        let comparison = match &self.cache {
            Some((_, Ok(comparison))) => comparison,
            Some((_, Err(message))) => return note(frame, message),
            None => return,
        };

        let row = frame.ui.m(frame.ui.theme.row_height);
        let gap = frame.ui.m(frame.ui.theme.gap * 2.0);
        let inner = frame.ui.m(frame.ui.theme.padding * 0.5);
        let (dim, text) = (frame.ui.theme.text_dim, frame.ui.theme.text);
        let index = Style::row().width_px(frame.ui.m(56.0)).height_px(row);
        // A cell is a coloured box with the text inset from its edge. The
        // heading uses the same box without a fill so names sit over numbers.
        let cell = Style::row().width_px(frame.ui.m(190.0)).shrink(1.0).height_px(row).padding_xy(inner, 0.0);
        let fill = Style::row().grow(1.0).shrink(1.0).height_px(row);

        frame.begin(Style::column().padding(pad));
        frame.label(&format!(
            "{} against {}: tolerance {} %, {} absolute where the reference is zero",
            set.name,
            reference.name,
            number(self.relative as f64, 4),
            number(self.absolute, 3)
        ));
        frame.label(&verdict(comparison, set));
        frame.end();

        // Two summaries side by side: every column at its worst, and one
        // row cell by cell.
        let inspected = (self.inspect.max(1) as usize - 1).min(set.rows().saturating_sub(1));
        frame.begin(Style::row().padding_xy(pad, 0.0).gap(pad));
        column_verdicts(frame, &self.digest, comparison, set);
        row_detail(frame, comparison, (set, reference), inspected, self.convention, notation);
        frame.end();
        frame.begin(Style::row().height_px(pad));
        frame.end();
        frame.ui.add_separator_row();

        // Same strip reservation as the data table, for the same reason.
        let reserved = frame.ui.m(frame.ui.theme.scrollbar) + frame.ui.m(frame.ui.theme.scrollbar_gap);
        let edges = Edges { left: pad, right: pad.max(reserved), ..Edges::default() };
        frame.begin(Style::row().height_px(row).padding_edges(edges).gap(gap));
        frame.label_mono("#", dim, TextAlign::Right, index);
        for column in set.columns() {
            frame.begin(cell);
            frame.label_mono(&column.name, dim, TextAlign::Right, fill);
            frame.end();
        }
        frame.end();
        frame.ui.add_separator_row();

        // With the filter the listing holds the failing rows alone.
        let listing: Option<&[usize]> =
            if self.only_failing { Some(&self.digest.failing_rows[..]) } else { None };
        let count = listing.map_or(set.rows(), |rows| rows.len());
        let (mut offset, view) = frame.scroll_view(COMPARE);
        let view = if view > 0.0 { view } else { frame.ui.viewport().h };
        // A jump is applied before the rows are chosen, so this frame
        // already declares the rows around its target. The target stands a
        // third of the view below the top. A row the filter leaves out is
        // not jumped to.
        if let Some(target) = self.jump.take() {
            let at = match listing {
                Some(rows) => rows.iter().position(|listed| *listed == target),
                None => Some(target),
            };
            if let Some(at) = at {
                let limit = (count as f32 * row - view).max(0.0);
                offset = (at as f32 * row - view * 0.3).clamp(0.0, limit);
                frame.scroll_to(COMPARE, offset);
            }
        }
        let first = ((offset / row).floor() as usize).min(count);
        let last = (((offset + view) / row).ceil() as usize + 1).min(count);

        frame.begin_scroll(COMPARE, Style::column().grow(1.0).shrink(1.0).padding_xy(pad, 0.0));
        // The filter can leave nothing to list, which reads as a failure of
        // the view unless it is said.
        if self.only_failing && count == 0 {
            frame.label_dim("No cell exceeds the tolerance, so the filter leaves no row.");
            frame.label_dim("Turn off Failing rows only in the COMPARE group to list every row.");
        }
        frame.begin(Style::row().height_px(first as f32 * row));
        frame.end();
        let (accent, mode) = (frame.ui.theme.accent, self.cell_mode);
        for at in first..last {
            let r = listing.map_or(at, |rows| rows[at]);
            frame.begin(Style::row().height_px(row).gap(gap));
            // The number of the inspected row is marked.
            let mark = if r == inspected { accent } else { dim };
            frame.label_mono(&(r + 1).to_string(), mark, TextAlign::Right, index);
            for judged in &comparison.cells[r * comparison.columns..(r + 1) * comparison.columns] {
                frame.begin_frame(cell, heat(judged.ratio), Color::TRANSPARENT);
                frame.label_mono(&cell_shown(judged, mode), text, TextAlign::Right, fill);
                frame.end();
            }
            frame.end();
        }
        frame.begin(Style::row().height_px((count - last) as f32 * row));
        frame.end();
        frame.end_scroll();
    }

    /// Brings the column statistics up to the selected set. They are taken
    /// again when another set is selected or the list of sets changed; the
    /// conventions do not enter, because a conjugate has the same real part
    /// and the same modulus.
    fn refresh_stats(&mut self) {
        let key = (self.selected, self.generation);
        if self.stats.as_ref().is_some_and(|(known, _)| *known == key) {
            return;
        }
        self.stats = self
            .sets
            .get(self.selected)
            .map(|set| (key, set.columns().iter().map(ColumnStats::of).collect()));
    }

    /// Declares the side panel group that configures the comparison view:
    /// which rows the table lists, what a cell shows, and which row is
    /// shown cell by cell. The two buttons move that row to the worst cell
    /// and to the next row with a failing cell, and scroll the table there.
    pub fn compare_panel(&mut self, frame: &mut Frame<'_>) {
        if frame.begin_group("COMPARE") {
            frame.toggle("Failing rows only", &mut self.only_failing);
            self.cell_mode = self.cell_mode.min(CELL_MODES.len() - 1);
            frame.combo("Cells show", &mut self.cell_mode, &CELL_MODES);

            let rows = self.sets.get(self.selected).map_or(1, |set| set.rows());
            let rows = rows.clamp(1, u32::MAX as usize) as u32;
            self.inspect = self.inspect.clamp(1, rows);
            frame.begin_disabled(rows < 2);
            frame.slider_u32("Inspect row", &mut self.inspect, 1, rows, "");
            frame.end_disabled();

            let worst = match &self.cache {
                Some((_, Ok(comparison))) => comparison.worst.map(|at| at / comparison.columns.max(1)),
                _ => None,
            };
            frame.begin_disabled(worst.is_none());
            if frame.button("Go to worst cell") {
                if let Some(row) = worst {
                    (self.inspect, self.jump) = (row as u32 + 1, Some(row));
                }
            }
            frame.end_disabled();

            // Past the last failing row the search starts over at the first.
            let failing = &self.digest.failing_rows;
            frame.begin_disabled(failing.is_empty());
            if frame.button("Next failing row") {
                let current = self.inspect as usize - 1;
                let next = failing.iter().copied().find(|row| *row > current).or(failing.first().copied());
                if let Some(row) = next {
                    (self.inspect, self.jump) = (row as u32 + 1, Some(row));
                }
            }
            frame.end_disabled();
            frame.hint("A cell is green within the tolerance, amber at it and red beyond it.");
            frame.hint("The number of the inspected row is marked in the table.");
        }
        frame.end_group();
    }

    /// Declares the table of the selected set, filling the container it is
    /// called in.
    pub fn table(&mut self, frame: &mut Frame<'_>, notation: &Notation) {
        self.refresh_stats();
        let pad = frame.ui.m(frame.ui.theme.padding);
        let Some(set) = self.sets.get(self.selected) else {
            frame.begin(Style::column().grow(1.0).shrink(1.0).padding(pad));
            frame.label_dim("No data set is loaded. Drop a file onto the window or import the clipboard.");
            frame.end();
            return;
        };

        let row = frame.ui.m(frame.ui.theme.row_height);
        let gap = frame.ui.m(frame.ui.theme.gap * 2.0);
        let (dim, text) = (frame.ui.theme.text_dim, frame.ui.theme.text);
        // Cells give way together when the window is narrower than the table.
        let index = Style::row().width_px(frame.ui.m(56.0)).height_px(row);
        let cell = Style::row().width_px(frame.ui.m(190.0)).shrink(1.0).height_px(row);

        let stats = self.stats.as_ref().map(|(_, stats)| &stats[..]);
        set_summary(frame, set, stats, self.convention, notation);

        // The scrolling container below keeps its content clear of the scroll
        // indicator. The heading reserves the same strip, so both lay their
        // cells out over one width and the columns line up.
        let reserved = frame.ui.m(frame.ui.theme.scrollbar) + frame.ui.m(frame.ui.theme.scrollbar_gap);
        let edges = Edges { left: pad, right: pad.max(reserved), ..Edges::default() };
        frame.begin(Style::row().height_px(row).padding_edges(edges).gap(gap));
        frame.label_mono("#", dim, TextAlign::Right, index);
        for column in set.columns() {
            let heading = if column.dim.is_none() {
                column.name.clone()
            } else {
                format!("{} [{}]", column.name, unit_text(column.dim))
            };
            frame.label_mono(&heading, dim, TextAlign::Right, cell);
        }
        frame.end();
        frame.ui.add_separator_row();

        // Row window from the scroll state of the previous frame. Before the
        // first layout the view height is unknown and the viewport stands in.
        let (offset, view) = frame.scroll_view(TABLE);
        let view = if view > 0.0 { view } else { frame.ui.viewport().h };
        let count = set.rows();
        let first = ((offset / row).floor() as usize).min(count);
        let last = (((offset + view) / row).ceil() as usize + 1).min(count);

        frame.begin_scroll(TABLE, Style::column().grow(1.0).shrink(1.0).padding_xy(pad, 0.0));
        frame.begin(Style::row().height_px(first as f32 * row));
        frame.end();
        for r in first..last {
            frame.begin(Style::row().height_px(row).gap(gap));
            frame.label_mono(&(r + 1).to_string(), dim, TextAlign::Right, index);
            for c in 0..set.columns().len() {
                let value = set.value(r, c, self.convention);
                let shade = if value.z.is_finite() { text } else { NOT_FINITE };
                frame.label_mono(&notation.value(&value), shade, TextAlign::Right, cell);
            }
            frame.end();
        }
        frame.begin(Style::row().height_px((count - last) as f32 * row));
        frame.end();
        frame.end_scroll();
    }
}

/// The set of a name among loaded sets.
fn find<'a>(sets: &'a [Arc<Dataset>], set: &str) -> Result<&'a Dataset, String> {
    let found = sets.iter().find(|data| data.name == set).map(|data| &**data);
    found.ok_or_else(|| format!("{} is not a data set", set))
}

/// One cell of a set among `sets`, read in the convention `reading`; see
/// `Tables::cell`.
fn cell_in(
    sets: &[Arc<Dataset>],
    reading: Convention,
    set: &str,
    row: usize,
    column: Option<usize>,
) -> Result<Value, String> {
    let data = find(sets, set)?;
    let columns = data.columns().len();
    let column = match column {
        Some(column) => column,
        None if columns == 1 => 1,
        None => return Err(format!("{} has {} columns, write {}[row, column]", set, columns, set)),
    };
    if row > data.rows() {
        return Err(format!("{} has rows 1 to {}", set, data.rows()));
    }
    if column > columns {
        return Err(format!("{} has columns 1 to {}", set, columns));
    }
    Ok(data.value(row - 1, column - 1, reading))
}

/// One column of a set among `sets`, read in the convention `reading`; see
/// `Tables::column`.
fn column_in(sets: &[Arc<Dataset>], reading: Convention, set: &str, column: usize) -> Result<Vec<Value>, String> {
    let data = find(sets, set)?;
    let columns = data.columns().len();
    if column > columns {
        return Err(format!("{} has columns 1 to {}", set, columns));
    }
    Ok((0..data.rows()).map(|row| data.value(row, column - 1, reading)).collect())
}

/// The sets and the reading convention of a library at one moment, for an
/// evaluation that outlives the frame. The sets are shared with the library
/// and are never changed in place while shared.
struct Frozen {
    sets: Vec<Arc<Dataset>>,
    convention: Convention,
}

impl Tables for Frozen {
    fn cell(&self, set: &str, row: usize, column: Option<usize>) -> Result<Value, String> {
        cell_in(&self.sets, self.convention, set, row, column)
    }

    fn column(&self, set: &str, column: usize) -> Result<Vec<Value>, String> {
        column_in(&self.sets, self.convention, set, column)
    }

    fn snapshot(&self) -> SharedTables {
        Arc::new(Frozen { sets: self.sets.clone(), convention: self.convention })
    }
}

/// Cells for expressions. Values are read in the convention of the library,
/// the same one the table shows.
impl Tables for Library {
    fn cell(&self, set: &str, row: usize, column: Option<usize>) -> Result<Value, String> {
        cell_in(&self.sets, self.convention, set, row, column)
    }

    fn column(&self, set: &str, column: usize) -> Result<Vec<Value>, String> {
        column_in(&self.sets, self.convention, set, column)
    }

    fn snapshot(&self) -> SharedTables {
        Arc::new(Frozen { sets: self.sets.clone(), convention: self.convention })
    }
}

/// Unit a column is stated in: the named unit of its dimension, the product
/// of base units where there is none, and a dash for a pure number.
fn unit_text(dim: Dimension) -> String {
    if dim.is_none() {
        return "-".to_string();
    }
    unit::shown(dim).map_or_else(|| dim.to_string(), |named| named.symbol.to_string())
}

/// Text of one end of the stretch of a column, or a note that the column
/// holds no finite value.
fn bound_text(x: f64, stats: &ColumnStats, dim: Dimension, notation: &Notation) -> String {
    if stats.low > stats.high {
        return "n/a".to_string();
    }
    notation.value(&Value::new(Complex::real(x), dim))
}

/// Text of a comparison cell in a mode of `CELL_MODES`. The phase of a cell
/// that was judged absolutely, or that holds no number, is a dash; a ratio
/// that is not finite reads as beyond every tolerance.
fn cell_shown(cell: &Cell, mode: usize) -> String {
    match mode {
        1 if cell.absolute || !cell.deviation.is_finite() => "-".to_string(),
        1 => format!("{} deg", number(cell.degrees, 3)),
        2 if cell.ratio.is_finite() => format!("{} %", number(cell.ratio * 100.0, 3)),
        2 => "beyond".to_string(),
        _ => cell_text(cell),
    }
}

/// Declares what is known about a set above its table: its size, the
/// conventions it is written and read in, where its text came from, and one
/// line for every column with its unit and the stretch of its values. The
/// stretch of a real column is its least and greatest value, that of a
/// complex one its least and greatest modulus.
fn set_summary(
    frame: &mut Frame<'_>,
    set: &Dataset,
    stats: Option<&[ColumnStats]>,
    reading: Convention,
    notation: &Notation,
) {
    let pad = frame.ui.m(frame.ui.theme.padding);
    let gap = frame.ui.m(frame.ui.theme.gap * 2.0);
    let row = frame.ui.m(frame.ui.theme.row_height);
    let (dim, text) = (frame.ui.theme.text_dim, frame.ui.theme.text);

    frame.begin(Style::column().padding(pad).gap(frame.ui.m(frame.ui.theme.gap)));
    frame.label(&format!(
        "{}: {} rows x {} columns, written as {}, read as {}",
        set.name,
        set.rows(),
        set.columns().len(),
        Convention::LABELS[set.convention as usize],
        Convention::LABELS[reading as usize]
    ));
    frame.label_dim(&format!("source {}   hash {:016x}", set.source.origin, set.source.hash));

    if let Some(stats) = stats {
        // The heading reserves the strip the scrolling lines below keep
        // clear of their indicator, so both lay out over one width.
        let reserved = frame.ui.m(frame.ui.theme.scrollbar) + frame.ui.m(frame.ui.theme.scrollbar_gap);
        let edges = Edges { left: pad, right: pad.max(reserved), ..Edges::default() };
        let name = Style::row().width_px(frame.ui.m(170.0)).shrink(1.0).height_px(row);
        let short = Style::row().width_px(frame.ui.m(100.0)).shrink(1.0).height_px(row);
        let wide = Style::row().width_px(frame.ui.m(180.0)).shrink(1.0).height_px(row);

        if frame.begin_group_titled("COLUMNS", Style::column(), true) {
            frame.begin(Style::row().height_px(row).gap(gap).padding_edges(edges));
            frame.label_mono("column", dim, TextAlign::Left, name);
            frame.label_mono("unit", dim, TextAlign::Left, short);
            frame.label_mono("kind", dim, TextAlign::Left, short);
            frame.label_mono("least", dim, TextAlign::Right, wide);
            frame.label_mono("greatest", dim, TextAlign::Right, wide);
            frame.label_mono("not finite", dim, TextAlign::Right, short);
            frame.end();

            let shown = stats.len().min(SUMMARY_ROWS) as f32;
            frame.begin_scroll("lines", Style::column().height_px(shown * row).padding_xy(pad, 0.0));
            for (column, stat) in set.columns().iter().zip(stats) {
                let kind = if stat.complex { "complex |z|" } else { "real" };
                let flaw = if stat.invalid > 0 { NOT_FINITE } else { dim };
                frame.begin(Style::row().height_px(row).gap(gap));
                frame.label_mono(&column.name, text, TextAlign::Left, name);
                frame.label_mono(&unit_text(column.dim), dim, TextAlign::Left, short);
                frame.label_mono(kind, dim, TextAlign::Left, short);
                frame.label_mono(&bound_text(stat.low, stat, column.dim, notation), text, TextAlign::Right, wide);
                frame.label_mono(&bound_text(stat.high, stat, column.dim, notation), text, TextAlign::Right, wide);
                frame.label_mono(&stat.invalid.to_string(), flaw, TextAlign::Right, short);
                frame.end();
            }
            frame.end_scroll();
        }
        frame.end_group();
    }
    frame.end();
    frame.ui.add_separator_row();
}

/// Declares one line for every column of a comparison: its worst cell, the
/// row that cell stands in and the counts of its failing and absolutely
/// judged cells. The group takes its share of the row it is declared in.
fn column_verdicts(frame: &mut Frame<'_>, digest: &Digest, comparison: &Comparison, set: &Dataset) {
    let row = frame.ui.m(frame.ui.theme.row_height);
    let gap = frame.ui.m(frame.ui.theme.gap * 2.0);
    let pad = frame.ui.m(frame.ui.theme.padding);
    let inner = frame.ui.m(frame.ui.theme.padding * 0.5);
    let reserved = frame.ui.m(frame.ui.theme.scrollbar) + frame.ui.m(frame.ui.theme.scrollbar_gap);
    let edges = Edges { left: pad, right: pad.max(reserved), ..Edges::default() };
    let (dim, text) = (frame.ui.theme.text_dim, frame.ui.theme.text);
    let name = Style::row().width_px(frame.ui.m(150.0)).shrink(1.0).height_px(row);
    let cell = Style::row().width_px(frame.ui.m(150.0)).shrink(1.0).height_px(row).padding_xy(inner, 0.0);
    let count = Style::row().width_px(frame.ui.m(80.0)).shrink(1.0).height_px(row);
    let fill = Style::row().grow(1.0).shrink(1.0).height_px(row);

    if frame.begin_group_titled("WORST BY COLUMN", Style::column().grow(1.0).shrink(1.0), true) {
        frame.begin(Style::row().height_px(row).gap(gap).padding_edges(edges));
        frame.label_mono("column", dim, TextAlign::Left, name);
        frame.begin(cell);
        frame.label_mono("worst cell", dim, TextAlign::Right, fill);
        frame.end();
        frame.label_mono("row", dim, TextAlign::Right, count);
        frame.label_mono("failing", dim, TextAlign::Right, count);
        frame.label_mono("absolute", dim, TextAlign::Right, count);
        frame.end();

        let shown = digest.columns.len().min(SUMMARY_ROWS) as f32;
        frame.begin_scroll("lines", Style::column().height_px(shown * row).padding_xy(pad, 0.0));
        for (k, (column, verdict)) in set.columns().iter().zip(&digest.columns).enumerate() {
            let Some(worst) = comparison.cells.get(verdict.worst * comparison.columns + k) else { continue };
            let failing = if verdict.failing > 0 { text } else { dim };
            frame.begin(Style::row().height_px(row).gap(gap));
            frame.label_mono(&column.name, text, TextAlign::Left, name);
            frame.begin_frame(cell, heat(worst.ratio), Color::TRANSPARENT);
            frame.label_mono(&cell_text(worst), text, TextAlign::Right, fill);
            frame.end();
            frame.label_mono(&(verdict.worst + 1).to_string(), dim, TextAlign::Right, count);
            frame.label_mono(&verdict.failing.to_string(), failing, TextAlign::Right, count);
            frame.label_mono(&verdict.absolute.to_string(), dim, TextAlign::Right, count);
            frame.end();
        }
        frame.end_scroll();
    }
    frame.end_group();
}

/// Declares one row of a comparison cell by cell: for every column the
/// value, the reference, the judged deviation and the phase between the
/// two. `sets` are the compared set and its reference, which the comparison
/// has found to be of one shape; `row_index` counts from nought and both
/// are read in the convention `reading`.
fn row_detail(
    frame: &mut Frame<'_>,
    comparison: &Comparison,
    sets: (&Dataset, &Dataset),
    row_index: usize,
    reading: Convention,
    notation: &Notation,
) {
    let (set, reference) = sets;
    let row = frame.ui.m(frame.ui.theme.row_height);
    let gap = frame.ui.m(frame.ui.theme.gap * 2.0);
    let pad = frame.ui.m(frame.ui.theme.padding);
    let inner = frame.ui.m(frame.ui.theme.padding * 0.5);
    let reserved = frame.ui.m(frame.ui.theme.scrollbar) + frame.ui.m(frame.ui.theme.scrollbar_gap);
    let edges = Edges { left: pad, right: pad.max(reserved), ..Edges::default() };
    let (dim, text, accent) = (frame.ui.theme.text_dim, frame.ui.theme.text, frame.ui.theme.accent);
    let name = Style::row().width_px(frame.ui.m(150.0)).shrink(1.0).height_px(row);
    let value = Style::row().width_px(frame.ui.m(190.0)).shrink(1.0).height_px(row);
    let cell = Style::row().width_px(frame.ui.m(150.0)).shrink(1.0).height_px(row).padding_xy(inner, 0.0);
    let phase = Style::row().width_px(frame.ui.m(90.0)).shrink(1.0).height_px(row);
    let fill = Style::row().grow(1.0).shrink(1.0).height_px(row);

    if frame.begin_group_titled("INSPECTED ROW", Style::column().grow(1.0).shrink(1.0), true) {
        frame.begin(Style::row().height_px(row).gap(gap).padding_edges(edges));
        frame.label_mono(&format!("row {}", row_index + 1), accent, TextAlign::Left, name);
        frame.label_mono(&set.name, dim, TextAlign::Right, value);
        frame.label_mono(&reference.name, dim, TextAlign::Right, value);
        frame.begin(cell);
        frame.label_mono("deviation", dim, TextAlign::Right, fill);
        frame.end();
        frame.label_mono("phase", dim, TextAlign::Right, phase);
        frame.end();

        let shown = set.columns().len().min(SUMMARY_ROWS) as f32;
        frame.begin_scroll("lines", Style::column().height_px(shown * row).padding_xy(pad, 0.0));
        for (k, column) in set.columns().iter().enumerate() {
            let Some(judged) = comparison.cells.get(row_index * comparison.columns + k) else { continue };
            let (ours, theirs) = (set.value(row_index, k, reading), reference.value(row_index, k, reading));
            frame.begin(Style::row().height_px(row).gap(gap));
            frame.label_mono(&column.name, text, TextAlign::Left, name);
            frame.label_mono(&notation.value(&ours), text, TextAlign::Right, value);
            frame.label_mono(&notation.value(&theirs), text, TextAlign::Right, value);
            frame.begin_frame(cell, heat(judged.ratio), Color::TRANSPARENT);
            frame.label_mono(&cell_text(judged), text, TextAlign::Right, fill);
            frame.end();
            frame.label_mono(&cell_shown(judged, 1), dim, TextAlign::Right, phase);
            frame.end();
        }
        frame.end_scroll();
    }
    frame.end_group();
}

/// Reads an absolute tolerance: a finite number that is not negative.
fn parse_tolerance(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|x| x.is_finite() && *x >= 0.0)
}

/// Fill of a comparison cell: green at no deviation, amber at the tolerance,
/// red beyond it. A ratio that is not a number is beyond it as well.
fn heat(ratio: f64) -> Color {
    if !(ratio <= 1.0) {
        return Color::hex(0x7A2A22);
    }
    Color::hex(0x1F3D2B).lerp(Color::hex(0x5C4A1C), ratio as f32)
}

/// Text of a comparison cell. An absolute cell says so, because its number is
/// in the unit of the column and not in percent.
fn cell_text(cell: &Cell) -> String {
    if !cell.deviation.is_finite() {
        "n/a".to_string()
    } else if cell.absolute {
        format!("{} abs", number(cell.deviation, 3))
    } else {
        format!("{} %", number(cell.deviation, 3))
    }
}

/// One line naming the worst cell, its margin to the tolerance as a share of
/// the tolerance, and the counts of failing and absolutely judged cells.
fn verdict(comparison: &Comparison, set: &Dataset) -> String {
    let Some(at) = comparison.worst else { return String::new() };
    let (row, column) = (at / comparison.columns, at % comparison.columns);
    let cell = &comparison.cells[at];

    let size = if !cell.deviation.is_finite() {
        "not a number".to_string()
    } else if cell.absolute {
        format!("{} absolute", number(cell.deviation, 3))
    } else {
        format!("{} %, {} deg", number(cell.deviation, 3), number(cell.degrees, 3))
    };
    let margin = (1.0 - cell.ratio) * 100.0;
    let margin = if margin.is_finite() {
        format!("margin {} % of the tolerance", number(margin, 3))
    } else {
        "no margin".to_string()
    };
    format!(
        "worst cell: row {}, column {}: {}; {}; {} of {} cells exceed the tolerance, {} judged absolutely",
        row + 1,
        set.columns()[column].name,
        size,
        margin,
        comparison.failing,
        comparison.cells.len(),
        comparison.absolute
    )
}

/// Last component of a path written with either separator, or the whole text
/// when it has none.
fn last_component(origin: &str) -> &str {
    origin.rsplit(['\\', '/']).next().unwrap_or(origin)
}