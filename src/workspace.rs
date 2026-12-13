//! Calculator workspace: the session, the result history, the data library
//! and the widgets that show them.
//!
//! The history keeps the answer of every line beside its text, so a change of
//! notation reformats what is already on screen instead of applying to new
//! lines only. Formatting happens when a line is run or the notation changes,
//! never per frame.
//!
//! History rows have one fixed height. Only the rows inside the scrolled view
//! are declared; the rest are stood in for by two spacers, which keeps the
//! cost of a frame independent of the length of the session.

use crate::calc::eval::{Angles, Answer, Session};
use crate::calc::format::{number, Form, ImaginaryUnit, Notation, DIGITS_RANGE};
use crate::calc::value::LOSS_THRESHOLD;
use crate::calc::CalcError;
use crate::config::ini::Ini;
use crate::config::ConfigEnum;
use crate::gui::layout::{Align, Edges, Style};
use crate::gui::widgets::PromptEvent;
use crate::gui::{Frame, Icon, TextAlign};
use crate::font::{FontId, FontSystem};
use crate::gui::Ui;
use crate::library::{Library, Report};
use crate::render::DrawList;
use crate::graph::Graph;
use crate::render::{Renderer, SceneLayer};
use crate::scene::Scene;
use crate::vector_sum::VectorSum;
use crate::render::Color;
use crate::pool::Pool;
use std::path::Path;
use std::sync::Arc;

/// Section of the settings file that holds the notation.
const SECTION: &str = "notation";

/// Widget names. Both are declared in the root identity scope.
const HISTORY: &str = "history";
const PROMPT: &str = "prompt";

/// Width of the side panel in logical units.
const SIDEBAR: f32 = 286.0;

/// Bounds of the significant digit setting.
const MIN_DIGITS: u32 = DIGITS_RANGE.0;
const MAX_DIGITS: u32 = DIGITS_RANGE.1;

/// Evaluations the preview of the prompt line may spend. The preview runs on
/// the thread that draws after every edit, so it is given a hundredth of
/// what a submitted line gets; a line that needs more shows no preview.
const PREVIEW_BUDGET: u32 = 20_000;

/// Text colour of a failed line: lighter than the danger colour of the theme,
/// which is tuned as a fill and is too dark to read as text.
const ERROR_TEXT: Color = Color::hex(0xE5775A);

impl ConfigEnum for Form {
    fn variants() -> &'static [&'static str] {
        &["cartesian", "polar"]
    }

    fn to_config(&self) -> &'static str {
        match self {
            Form::Cartesian => "cartesian",
            Form::Polar => "polar",
        }
    }

    fn from_config(value: &str) -> Option<Form> {
        match value {
            "cartesian" => Some(Form::Cartesian),
            "polar" => Some(Form::Polar),
            _ => None,
        }
    }
}

impl ConfigEnum for ImaginaryUnit {
    fn variants() -> &'static [&'static str] {
        &["i", "j"]
    }

    fn to_config(&self) -> &'static str {
        self.symbol()
    }

    fn from_config(value: &str) -> Option<ImaginaryUnit> {
        match value {
            "i" => Some(ImaginaryUnit::I),
            "j" => Some(ImaginaryUnit::J),
            _ => None,
        }
    }
}

impl ConfigEnum for Angles {
    fn variants() -> &'static [&'static str] {
        &["radians", "degrees"]
    }

    fn to_config(&self) -> &'static str {
        match self {
            Angles::Radians => "radians",
            Angles::Degrees => "degrees",
        }
    }

    fn from_config(value: &str) -> Option<Angles> {
        match value {
            "radians" => Some(Angles::Radians),
            "degrees" => Some(Angles::Degrees),
            _ => None,
        }
    }
}

/// One line of the history.
struct Entry {
    input: String,
    /// Kept so the text can be produced again in another notation. `None` for
    /// a failed line and for a report, whose texts never change.
    answer: Option<Answer>,
    text: String,
    failed: bool,
    /// Digits the line lost to cancellation, kept so the note survives a
    /// change of notation. Nought for a line that has none.
    lost: f64,
    /// Integrand evaluations the line made, kept for the same reason.
    evaluations: u32,
    /// Byte offset in `input` a failure belongs to, on a character boundary.
    /// The input is shown in the error colour from there on.
    fault: Option<usize>,
}

/// What the line in the prompt would give, with everything it was evaluated
/// from, so a frame without a change evaluates nothing.
struct Preview {
    /// The line, without the blanks around it.
    source: String,
    /// Fingerprint of what the line reads; see `Session::preview_signature`.
    signature: u64,
    /// One based row of the graph that owns the name the line would set,
    /// when one does.
    owner: Option<usize>,
    notation: Notation,
    /// Text shown under the prompt; empty when there is nothing to show.
    text: String,
    /// The text states why the line cannot be evaluated as it stands.
    failed: bool,
}

/// Indices of the views chosen from the caption strip.
const TAB_CONSOLE: usize = 0;
const TAB_DATA: usize = 1;
const TAB_COMPARE: usize = 2;
const TAB_VECTORS: usize = 3;
const TAB_GRAPH: usize = 4;
const TAB_SCENE: usize = 5;
const TAB_SETTINGS: usize = 6;

pub struct Workspace {
    session: Session,
    notation: Notation,
    /// Notation the cached texts were produced with.
    rendered: Notation,
    entries: Vec<Entry>,
    /// Formatted variable values, parallel to `Session::variables`.
    variables: Vec<String>,
    prompt: String,
    /// History position the prompt shows while stepping with the arrow keys;
    /// equal to the entry count when it shows a line of its own.
    recall: usize,
    library: Library,
    vectors: VectorSum,
    graph: Graph,
    scene: Scene,
    /// Counts the events after which an expression may evaluate differently:
    /// lines run in the console and imports. Views that cache evaluated
    /// expressions compare it with the count they were computed at.
    revision: u64,
    /// Threads the views evaluate on, and the number of them that was asked
    /// for when the pool was made.
    pool: Arc<Pool>,
    threads: usize,
    tab: usize,
    /// The history is to scroll to its newest line on the next frame. Set by
    /// entries that arrive outside the declaration of a frame.
    follow: bool,
    preview: Preview,
}

impl Workspace {
    /// Starts an empty session with the notation stored in the settings.
    pub fn new(ini: &Ini) -> Workspace {
        let defaults = Notation::default();
        let notation = Notation {
            form: ini.get_enum(SECTION, "form", defaults.form),
            imaginary: ini.get_enum(SECTION, "imaginary_unit", defaults.imaginary),
            digits: ini.get_u32_clamped(SECTION, "digits", defaults.digits, MIN_DIGITS, MAX_DIGITS),
        };
        let mut session = Session::new();
        session.set_angles(ini.get_enum(SECTION, "angles", Angles::Radians));
        Workspace {
            session,
            notation,
            rendered: notation,
            entries: Vec::new(),
            variables: Vec::new(),
            prompt: String::with_capacity(128),
            recall: 0,
            library: Library::new(ini),
            vectors: VectorSum::new(),
            graph: Graph::new(ini),
            scene: Scene::new(ini),
            revision: 0,
            pool: Arc::new(Pool::new(0)),
            threads: 0,
            tab: TAB_CONSOLE,
            follow: false,
            preview: Preview {
                source: String::new(),
                signature: 0,
                owner: None,
                notation,
                text: String::new(),
                failed: false,
            },
        }
    }

    /// Writes the notation into the settings document.
    pub fn store(&self, ini: &mut Ini) {
        ini.set_enum(SECTION, "form", self.notation.form);
        ini.set_enum(SECTION, "imaginary_unit", self.notation.imaginary);
        ini.set_u32(SECTION, "digits", self.notation.digits);
        ini.set_enum(SECTION, "angles", self.session.angles());
        self.library.store(ini);
        self.graph.store(ini);
        self.scene.store(ini);
    }

    /// Declares the view selector. The caller places it, in the caption
    /// strip; the selection lives here because an import has to be able to
    /// change it.
    pub fn view_tabs(&mut self, frame: &mut Frame<'_>) {
        let views = ["Console", "Data", "Compare", "Vectors", "Graph", "Scene", "Settings"];
        frame.tabs("view", &mut self.tab, &views);
    }

    /// States the share of a frame the graph and the scene wait for what is
    /// being evaluated, and the number of threads both evaluate on.
    ///
    /// The pool is kept from frame to frame and made anew only when another
    /// number of threads is asked for. Work that runs on the pool before is
    /// finished there.
    pub fn set_compute(&mut self, slice: std::time::Duration, threads: usize) {
        if self.threads != threads {
            (self.pool, self.threads) = (Arc::new(Pool::new(threads)), threads);
        }
        self.graph.set_slice(slice);
        self.graph.set_pool(&self.pool);
        self.scene.set_slice(slice);
        self.scene.set_pool(&self.pool);
    }

    /// True while the settings view is selected. That view belongs to the
    /// application, which declares it in place of `build`.
    pub fn shows_settings(&self) -> bool {
        self.tab == TAB_SETTINGS
    }

    /// Declares the console or the data table on the left and the side panel
    /// on the right.
    pub fn build(&mut self, frame: &mut Frame<'_>) {
        frame.ui.set_panel_width(SIDEBAR);
        // The request waits in the retained state of the container, so it is
        // honoured even when the console is not the tab on screen.
        if std::mem::take(&mut self.follow) {
            frame.scroll_to_end(HISTORY);
        }

        // The rows of the graph are lines of the session whichever view is
        // on screen.
        self.sync_graph();
        if self.tab == TAB_GRAPH {
            if self.graph.build(frame, &mut self.notation) {
                self.flip_angles();
            }
            // The panel of the axes edits the notation.
            if self.notation != self.rendered {
                self.reformat();
            }
            // An edit of this frame is run at once, so the picture of the
            // frame shows it.
            self.sync_graph();
            return;
        }
        // A slider that plays moves on whichever view is on screen. The
        // scene is waited for, so a costly one is finished and shown before
        // the next value is taken.
        let busy = self.tab == TAB_SCENE && self.scene.busy();
        if self.graph.animate(frame.ui.frame_dt() as f64, busy) {
            frame.ui.request_frame();
            self.sync_graph();
        }
        // The scene has a list panel of its own as well.
        if self.tab == TAB_SCENE {
            if self.scene.build(frame, &self.session, &self.library, self.revision, &mut self.graph) {
                self.flip_angles();
            }
            return;
        }

        frame.begin(Style::row().grow(1.0).shrink(1.0));
        frame.begin(Style::column().grow(1.0).shrink(1.0).min_w(frame.ui.m(240.0)));
        if self.tab == TAB_DATA {
            self.library.table(frame, &self.notation);
        } else if self.tab == TAB_COMPARE {
            self.library.comparison(frame, &self.notation);
        } else if self.tab == TAB_VECTORS {
            let (set, reading) = (self.library.selected(), self.library.convention());
            self.vectors.build(frame, set, reading, &self.notation);
        } else {
            self.toolbar(frame);
            frame.ui.add_separator_row();
            self.history(frame);
            frame.ui.add_separator_row();
            self.prompt_row(frame);
        }
        frame.end();
        self.sidebar(frame);
        frame.end();

        if self.notation != self.rendered {
            self.reformat();
        }
    }

    fn history(&mut self, frame: &mut Frame<'_>) {
        let gap = frame.ui.m(frame.ui.theme.gap);
        let number_width = frame.ui.m(36.0);
        let (faint, stripe) = (frame.ui.theme.text_faint, frame.ui.theme.panel.with_alpha(0.45));
        // Entry an icon of this frame was pressed on, and whether it was the
        // one that copies.
        let mut picked: Option<(usize, bool)> = None;
        let row = frame.ui.m(frame.ui.theme.row_height);
        let pitch = row * 2.0 + frame.ui.m(frame.ui.theme.gap);
        let pad = frame.ui.m(frame.ui.theme.padding);
        let (input_color, answer_color) = (frame.ui.theme.text_dim, frame.ui.theme.text);

        // The window of declared rows comes from the scroll state of the
        // previous frame, with one row of slack on each side. Before the first
        // layout the view height is unknown and the viewport stands in.
        let (offset, view) = frame.scroll_view(HISTORY);
        let view = if view > 0.0 { view } else { frame.ui.viewport().h };
        let count = self.entries.len();
        let first = ((offset / pitch).floor() as usize).saturating_sub(1).min(count);
        let last = (((offset + view) / pitch).ceil() as usize + 1).min(count);

        frame.begin_scroll(HISTORY, Style::column().grow(1.0).shrink(1.0).padding_xy(pad, 0.0));
        if count == 0 {
            frame.label_dim("A line is an expression, an assignment such as R = 50 ohm, a definition such as f(x) = x^2, or a comparison a ~ b.");
            frame.label_dim("Up and Down step through earlier lines. Control C with nothing selected copies the newest result.");
            frame.label_dim("Type an expression and press Enter, for example  50 ohm + j 2 pi 100 MHz 10 nH");
        }
        spacer(frame, first as f32 * pitch);
        // An entry is two lines: its number, the input and two icons, and
        // under the input the answer behind a sign. Every other entry stands
        // on a faint stripe. The widgets of an entry are scoped by its
        // place, which never changes while the entry is in the history.
        let number = Style::row().width_px(number_width).height_px(row);
        let sign = Style::row().width_px(frame.ui.m(12.0)).height_px(row);
        let piece = Style::row().shrink(1.0).height_px(row);
        let wide = Style::row().grow(1.0).shrink(1.0).height_px(row);
        for index in first..last {
            let entry = &self.entries[index];
            let color = if entry.failed { ERROR_TEXT } else { answer_color };
            let mark = match &entry.answer {
                _ if entry.failed => "!",
                Some(Answer::Value(_) | Answer::Difference(_)) => "=",
                _ => "",
            };
            frame.ui.begin_scope(&format!("e{}", index));
            let fill = if index % 2 == 1 { stripe } else { Color::TRANSPARENT };
            frame.begin_frame(Style::column().height_px(pitch), fill, Color::TRANSPARENT);

            frame.begin(Style::row().height_px(row).gap(gap).align(Align::Center));
            frame.label_mono(&(index + 1).to_string(), faint, TextAlign::Right, number);
            // The two parts of a failed input stand without a gap between
            // them, so the text reads as it was typed.
            frame.begin(piece);
            match entry.fault {
                Some(at) => {
                    let (head, tail) = entry.input.split_at(at);
                    frame.label_mono(head, input_color, TextAlign::Left, piece);
                    // A failure at the end of the line has no text to mark.
                    frame.label_mono(if tail.is_empty() { "?" } else { tail }, ERROR_TEXT, TextAlign::Left, piece);
                }
                None => frame.label_mono(&entry.input, input_color, TextAlign::Left, piece),
            }
            frame.end();
            frame.spacer(1.0);
            if frame.icon_button("reuse", Icon::Reuse) {
                picked = Some((index, false));
            }
            if frame.icon_button("copy", Icon::Copy) {
                picked = Some((index, true));
            }
            frame.end();

            frame.begin(Style::row().height_px(row).gap(gap));
            frame.strut(number_width);
            frame.label_mono(mark, color, TextAlign::Left, sign);
            frame.label_mono(&entry.text, color, TextAlign::Left, wide);
            frame.end();

            frame.end();
            frame.ui.end_scope();
        }
        spacer(frame, (count - last) as f32 * pitch);
        frame.end_scroll();

        match picked {
            Some((index, true)) => {
                let text = self.copy_text(&self.entries[index]);
                frame.ui.set_clipboard_text(&text);
            }
            Some((index, false)) => self.show_recalled(frame, index),
            None => {}
        }
    }

    fn prompt_row(&mut self, frame: &mut Frame<'_>) {
        let row = frame.ui.m(frame.ui.theme.row_height);
        let pad = frame.ui.m(frame.ui.theme.padding);
        let gap = frame.ui.m(frame.ui.theme.gap);
        let accent = frame.ui.theme.accent;

        frame.begin(Style::row().padding(pad).gap(gap).align(Align::Center));
        frame.label_mono(">", accent, TextAlign::Left, Style::row().height_px(row));
        let field = Style::row().grow(1.0).shrink(1.0).height_px(row);
        let event = frame.prompt(PROMPT, &mut self.prompt, field);
        frame.end();

        match event {
            PromptEvent::Submitted => self.submit(frame),
            PromptEvent::CopyRequested => self.copy_last(frame),
            PromptEvent::Previous if self.recall > 0 => self.show_recalled(frame, self.recall - 1),
            PromptEvent::Next if self.recall < self.entries.len() => {
                self.show_recalled(frame, self.recall + 1)
            }
            // An edited line is the operator's own again; the next step back
            // starts from the newest entry.
            PromptEvent::Changed => self.recall = self.entries.len(),
            _ => {}
        }

        // The preview follows the line as the event of this frame left it.
        // Its row is declared whether or not it holds text, so the history
        // above does not move while a line is typed.
        self.refresh_preview();
        let px = frame.ui.font_px();
        let line = frame.fonts.line_height(FontId::Mono, px);
        let lead = frame.fonts.measure(">", FontId::Mono, px) + gap;
        let color = if self.preview.failed { frame.ui.theme.text_faint } else { frame.ui.theme.text_dim };
        let edges = Edges { left: pad, right: pad, top: 0.0, bottom: pad };
        frame.begin(Style::row().height_px(line + pad).padding_edges(edges));
        frame.strut(lead);
        let fill = Style::row().grow(1.0).shrink(1.0).height_px(line);
        frame.label_mono(&self.preview.text, color, TextAlign::Left, fill);
        frame.end();
    }

    /// Declares the strip above the history: how many lines it holds and how
    /// many of them failed, and the buttons that copy the history as text
    /// and empty it. Neither button touches the session.
    fn toolbar(&mut self, frame: &mut Frame<'_>) {
        let pad = frame.ui.m(frame.ui.theme.padding);
        let gap = frame.ui.m(frame.ui.theme.gap);
        let failed = self.entries.iter().filter(|entry| entry.failed).count();

        frame.begin(Style::row().padding_xy(pad, gap).gap(gap).align(Align::Center));
        frame.label_dim(&format!("{} lines, {} failed", self.entries.len(), failed));
        frame.spacer(1.0);
        frame.begin_disabled(self.entries.is_empty());
        if frame.button("Copy all") {
            let text = self.transcript();
            frame.ui.set_clipboard_text(&text);
        }
        if frame.button("Clear history") {
            self.entries.clear();
            self.recall = 0;
        }
        frame.end_disabled();
        frame.end();
    }

    /// The history as text: every input on a line of its own and its answer
    /// indented under it. An entry without an input is its answer alone.
    fn transcript(&self) -> String {
        let mut text = String::new();
        for entry in &self.entries {
            if !entry.input.is_empty() {
                text.push_str(&entry.input);
                text.push('\n');
            }
            text.push_str("    ");
            text.push_str(&entry.text);
            text.push('\n');
        }
        text
    }

    /// Text one history line puts on the clipboard: the value alone for an
    /// evaluated or assigned line, with a list written out in full, and the
    /// printed line for every other.
    fn copy_text(&self, entry: &Entry) -> String {
        match &entry.answer {
            Some(Answer::Value(value)) | Some(Answer::Assigned { value, .. }) => {
                self.notation.listed(value, usize::MAX)
            }
            _ => entry.text.clone(),
        }
    }

    /// Evaluates the preview of the prompt line when the line, something it
    /// reads from the session, the row of the graph that owns its name or
    /// the notation changed since it was evaluated last. A slider that
    /// plays therefore costs a preview only where the line reads its name;
    /// a line that reads a data set follows every change of the session.
    /// The fingerprint itself is taken on every frame, which parses the
    /// line and hashes the values it reads.
    ///
    /// A name a row of the graph sets is refused as `submit` refuses it. A
    /// failure is kept as text as well: while a line is typed it is
    /// unfinished more often than wrong, and the caller shows it without
    /// emphasis.
    fn refresh_preview(&mut self) {
        let line = self.prompt.trim();
        let owner = self.graph.owner(line);
        let signature = if line.is_empty() { 0 } else { self.session.preview_signature(line, self.revision) };
        let held = &self.preview;
        let same = held.source == line && held.signature == signature && held.owner == owner;
        if same && held.notation == self.notation {
            return;
        }
        let (text, failed) = if line.is_empty() {
            (String::new(), false)
        } else if let Some(row) = owner {
            (format!("this name is set in row {} of the graph and is changed there", row), true)
        } else {
            match self.session.preview(line, &self.library, PREVIEW_BUDGET) {
                Some(Ok(answer)) => (format!("= {}", self.notation.answer(&answer)), false),
                Some(Err(error)) => (describe(line, &error), true),
                None => (String::new(), false),
            }
        };
        self.preview = Preview { source: line.to_string(), signature, owner, notation: self.notation, text, failed };
    }

    /// Runs the prompt line and appends it to the history.
    fn submit(&mut self, frame: &mut Frame<'_>) {
        let input = self.prompt.trim().to_string();
        self.prompt.clear();
        if input.is_empty() {
            return;
        }

        // A name a row of the graph sets is that row's to change.
        let outcome = match self.graph.owner(&input) {
            Some(row) => {
                let message = format!("this name is set in row {} of the graph and is changed there", row);
                Err(CalcError::new(0, message))
            }
            None => self.session.run_with(&input, &self.library),
        };
        let fault = outcome.as_ref().err().map(|error| boundary(&input, error.at));
        let (answer, text, lost, evaluations) = match outcome {
            Ok(answer) => {
                let (lost, evaluations) = (self.session.lost_digits(), self.session.evaluations());
                let text = answer_text(&self.notation, &answer, lost, evaluations);
                (Some(answer), text, lost, evaluations)
            }
            Err(error) => (None, describe(&input, &error), 0.0, 0),
        };
        let failed = answer.is_none();
        self.entries.push(Entry { input, answer, text, failed, lost, evaluations, fault });
        self.recall = self.entries.len();
        self.format_variables();
        self.revision += 1;
        frame.scroll_to_end(HISTORY);
    }

    /// Puts a history line, or the empty line past the newest one, into the
    /// prompt.
    fn show_recalled(&mut self, frame: &mut Frame<'_>, index: usize) {
        self.recall = index;
        self.prompt.clear();
        if let Some(entry) = self.entries.get(index) {
            self.prompt.push_str(&entry.input);
        }
        frame.caret_to_end(PROMPT);
    }

    fn sidebar(&mut self, frame: &mut Frame<'_>) {
        let margin = frame.ui.m(frame.ui.theme.panel_margin);
        let gap = frame.ui.m(frame.ui.theme.gap * 2.0);
        let (panel, border) = (frame.ui.theme.panel, frame.ui.theme.border);

        let width = frame.ui.m(SIDEBAR);
        frame.begin_frame(Style::column().width_px(width).padding(margin), panel, border);
        frame.begin_scroll("sidebar", Style::column().grow(1.0).shrink(1.0).gap(gap));

        if frame.begin_group("NOTATION") {
            let mut form = self.notation.form as usize;
            if frame.combo("Form", &mut form, &["Cartesian", "Polar"]) {
                self.notation.form = if form == 1 { Form::Polar } else { Form::Cartesian };
            }
            let mut imaginary = self.notation.imaginary as usize;
            if frame.combo("Imaginary unit", &mut imaginary, &["i", "j"]) {
                self.notation.imaginary =
                    if imaginary == 1 { ImaginaryUnit::J } else { ImaginaryUnit::I };
            }
            frame.slider_u32("Digits", &mut self.notation.digits, MIN_DIGITS, MAX_DIGITS, "");
            let mut angles = self.session.angles() as usize;
            if frame.combo("Angles", &mut angles, &["Radians", "Degrees"]) {
                self.session.set_angles(if angles == 1 { Angles::Degrees } else { Angles::Radians });
                // What the views evaluated so far was evaluated in the other
                // unit.
                self.revision += 1;
            }
        }
        frame.end_group();

        if frame.begin_group("VARIABLES") {
            if self.variables.is_empty() {
                frame.hint("No variables are defined.");
            }
            for ((name, _), text) in self.session.variables().iter().zip(&self.variables) {
                frame.readout(name, text);
            }
        }
        frame.end_group();

        if frame.begin_group("FUNCTIONS") {
            if self.session.functions().is_empty() {
                frame.hint("No functions are defined. Define one as f(x) = x^2.");
            }
            for function in self.session.functions() {
                frame.readout(&function.head, function.body_text());
            }
        }
        frame.end_group();

        // A change of a convention or the removal of a set alters what the
        // views read from the library.
        let edits = self.library.edits();
        if let Some(report) = self.library.panel(frame) {
            self.report(report);
        }
        if self.library.edits() != edits {
            self.revision += 1;
        }
        // A view shows only the group that configures it.
        if self.tab == TAB_COMPARE {
            self.library.compare_panel(frame);
        }
        if self.tab == TAB_VECTORS {
            self.vectors.panel(frame, self.library.selected());
        }

        frame.end_scroll();
        frame.end();
    }

    /// Prepares device side content for the frame that is about to be
    /// recorded. Called after the layout pass and before `draw`.
    pub fn prepare(&mut self, ui: &Ui, renderer: &mut Renderer) {
        if self.tab == TAB_SCENE {
            self.scene.prepare(ui, renderer);
        } else if self.tab == TAB_GRAPH {
            self.graph.prepare(ui, &self.session, &self.library);
        }
    }

    /// Scene layer of the frame, when the view on screen has one.
    pub fn layer(&mut self) -> Option<&mut dyn SceneLayer> {
        if self.tab == TAB_SCENE && self.scene.is_ready() {
            Some(&mut self.scene as &mut dyn SceneLayer)
        } else {
            None
        }
    }

    /// Destroys the device objects the views own. Called once, before the
    /// renderer is dropped.
    pub fn destroy(&mut self, renderer: &Renderer) {
        self.scene.destroy(renderer);
    }

    /// Draws the application drawn areas of the view declared last. Called
    /// after the layout pass, between the widget tree and its top layer.
    pub fn draw(&self, ui: &Ui, fonts: &mut FontSystem, list: &mut DrawList) {
        if self.tab == TAB_VECTORS {
            self.vectors.draw(ui, fonts, list);
        } else if self.tab == TAB_SCENE {
            self.scene.draw(ui, fonts, list);
        } else if self.tab == TAB_GRAPH {
            self.graph.draw(ui, fonts, list);
        }
    }

    /// Imports a file as a data set and reports the outcome in the history.
    pub fn import_file(&mut self, path: &Path) {
        let report = self.library.import_file(path);
        self.report(report);
    }

    /// Appends the outcome of an import to the history and shows the tab the
    /// operator needs next: the table of a new set, or the console with the
    /// reason there is none. The entry has no input line, so stepping back
    /// through the history passes it as an empty line.
    fn report(&mut self, report: Report) {
        let failed = report.is_err();
        let text = report.unwrap_or_else(|message| message);
        self.tab = if failed { TAB_CONSOLE } else { TAB_DATA };
        let input = String::new();
        self.entries.push(Entry { input, answer: None, text, failed, lost: 0.0, evaluations: 0, fault: None });
        self.recall = self.entries.len();
        self.follow = true;
        self.revision += 1;
    }

    /// Copies the newest result to the clipboard: the value alone for an
    /// evaluated or assigned line, so it can be pasted where a number is
    /// expected, and the printed pair for a comparison. A list is written
    /// out in full, whatever the history line shows of it.
    fn copy_last(&self, frame: &mut Frame<'_>) {
        let newest = self.entries.iter().rev().find_map(|entry| match &entry.answer {
            Some(Answer::Value(value)) | Some(Answer::Assigned { value, .. }) => {
                Some(self.notation.listed(value, usize::MAX))
            }
            Some(Answer::Difference(_)) => Some(entry.text.clone()),
            _ => None,
        });
        if let Some(text) = newest {
            frame.ui.set_clipboard_text(&text);
        }
    }

    /// Switches the unit of angles of the session between radians and
    /// degrees. What the views evaluated so far was evaluated in the other
    /// unit.
    fn flip_angles(&mut self) {
        let next = if self.session.angles() == Angles::Degrees { Angles::Radians } else { Angles::Degrees };
        self.session.set_angles(next);
        self.revision += 1;
    }

    /// Runs the rows of the graph against the session when either changed.
    fn sync_graph(&mut self) {
        if self.graph.sync(&mut self.session, &self.library, &self.notation, &mut self.revision) {
            self.format_variables();
        }
    }

    /// Reformats every cached text after a change of notation.
    fn reformat(&mut self) {
        for entry in &mut self.entries {
            if let Some(answer) = &entry.answer {
                entry.text = answer_text(&self.notation, answer, entry.lost, entry.evaluations);
            }
        }
        self.format_variables();
        self.graph.invalidate();
        self.rendered = self.notation;
    }

    fn format_variables(&mut self) {
        self.variables.clear();
        for (_, value) in self.session.variables() {
            self.variables.push(self.notation.quantity(value));
        }
    }
}

/// Text of an answer. A line whose worst addition or subtraction lost at
/// least `LOSS_THRESHOLD` digits to cancellation says so after the value.
/// A line that integrated states how many times its integrands were
/// evaluated.
fn answer_text(notation: &Notation, answer: &Answer, lost: f64, evaluations: u32) -> String {
    let mut text = notation.answer(answer);
    if evaluations > 0 {
        text.push_str(&format!("   ({} integrand evaluations)", evaluations));
    }
    if lost >= LOSS_THRESHOLD {
        text.push_str(&format!("   (cancellation lost {} digits)", number(lost, 2)));
    }
    text
}

/// Error text of a failed line, with the one based column of the failure. The
/// column counts characters, which is what an operator counts on screen.
fn describe(input: &str, error: &CalcError) -> String {
    let column = input.char_indices().take_while(|(offset, _)| *offset < error.at).count() + 1;
    format!("column {}: {}", column, error.message)
}

/// Largest character boundary of `text` at or below a byte offset.
fn boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Empty node of a stated height, standing in for undeclared history rows.
fn spacer(frame: &mut Frame<'_>, height: f32) {
    if height > 0.0 {
        frame.begin(Style::row().height_px(height));
        frame.end();
    }
}