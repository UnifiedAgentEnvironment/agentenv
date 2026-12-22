use super::{presentation, Args, ProgressMode};
use agentenv::console::{
    format::{self, Tone},
    tui,
};
use agentenv::{err, progress::Update, Result};
use crossterm::{
    cursor::{MoveTo, MoveUp, RestorePosition, SavePosition},
    queue,
    terminal::{self, Clear, ClearType},
};
use std::io::{self, IsTerminal, Write};

pub(super) enum Progress {
    Console(ConsoleProgress),
    Gui(Box<tui::Progress>),
}

impl Progress {
    pub(super) fn start(
        args: &Args,
        section: &str,
        workspace: &str,
        config_id: Option<&str>,
        steps: &[&str],
        stderr: bool,
    ) -> Result<Option<Self>> {
        if args.json || args.quiet {
            return Ok(None);
        }
        if matches!(args.progress_mode, ProgressMode::Gui) {
            let view = match config_id {
                Some(id) => tui::Progress::start_with_config(section, workspace, id, steps)?,
                None => tui::Progress::start(section, workspace, steps)?,
            };
            if let Some(view) = view {
                return Ok(Some(Self::Gui(Box::new(view))));
            }
        }
        ConsoleProgress::start(section, workspace, config_id, steps, stderr)
            .map(|view| Some(Self::Console(view)))
    }

    pub(super) fn streamed(&self) -> bool {
        matches!(self, Self::Console(_))
    }

    pub(super) fn report(&mut self, update: Update<'_>) -> Result<()> {
        let label = match update {
            Update::Phase(label) | Update::Task { label, .. } => agentenv::git_url::redact(label),
            _ => String::new(),
        };
        let message = agentenv::git_url::redact(update.message());
        let finding;
        let update = match update {
            Update::Phase(_) => Update::Phase(&label),
            Update::Task { .. } => Update::Task {
                label: &label,
                message: &message,
            },
            Update::TaskFinished { warning: Some(_) } => Update::TaskFinished {
                warning: Some(&message),
            },
            Update::TaskFinished { warning: None } => Update::TaskFinished { warning: None },
            Update::Substeps { completed, total } => Update::Substeps { completed, total },
            Update::Warning(_) => Update::Warning(&message),
            Update::Detail(_) => Update::Detail(&message),
            Update::Done(_) => Update::Done(&message),
            Update::Finding(check) => {
                let mut check = check.clone();
                check.id = agentenv::git_url::redact(&check.id);
                check.message = message;
                finding = check;
                Update::Finding(&finding)
            }
        };
        match self {
            Self::Console(view) => view.report(update),
            Self::Gui(view) => view.report(update),
        }
    }

    pub(super) fn note(&mut self, message: impl AsRef<str>) -> Result<()> {
        self.report(Update::Detail(message.as_ref()))
    }

    pub(super) fn warning(&mut self, message: &str) -> Result<()> {
        self.report(Update::Warning(message))
    }

    pub(super) fn done(&mut self, message: impl AsRef<str>) -> Result<()> {
        self.report(Update::Done(message.as_ref()))
    }

    pub(super) fn advance(&mut self) -> Result<()> {
        match self {
            Self::Console(view) => view.select_phase(view.current + 1),
            Self::Gui(view) => view.advance(),
        }
    }

    pub(super) fn finish(&mut self, status: impl Into<String>) -> Result<()> {
        let status = status.into();
        match self {
            Self::Console(view) => {
                view.current = view.steps.len();
                view.substeps = (0, 0);
                view.task = None;
                view.log(Level::Info, &status)?;
                view.clear_footer().map_err(output_error)
            }
            Self::Gui(view) => view.finish_and_wait(status),
        }
    }

    pub(super) fn fail(&mut self, status: String) -> Result<()> {
        match self {
            Self::Console(view) => {
                view.log(Level::Error, &status)?;
                view.clear_footer().map_err(output_error)
            }
            Self::Gui(view) => view.fail_and_wait(status),
        }
    }

    pub(super) fn show_error<T>(view: Option<&mut Self>, result: Result<T>) -> Result<T> {
        match view {
            Some(Self::Gui(view)) => tui::Progress::show_error(Some(view), result),
            Some(Self::Console(view)) => {
                if let Err(error) = &result {
                    // Preserve the operation error if the terminal cannot display it.
                    let _ = view.log(Level::Error, &error.message);
                }
                result
            }
            _ => result,
        }
    }
}

#[derive(Clone, Copy)]
enum Level {
    Step,
    Info,
    Warn,
    Error,
}

impl Level {
    fn prefix(self, stderr: bool) -> String {
        let (label, tone) = match self {
            Self::Step => ("[STEP]", Tone::Brand),
            Self::Info => ("[INFO]", Tone::Success),
            Self::Warn => ("[WARN]", Tone::Warning),
            Self::Error => ("[ERROR]", Tone::Error),
        };
        let padding = " ".repeat("[ERROR] ".len() - label.len());
        format!("{}{padding}", format::paint(label, tone, stderr))
    }
}

const LOG_PADDING: u16 = 2;
const RULE_PADDING: u16 = 1;
const FOOTER_ROWS: u16 = LOG_PADDING + 2 + RULE_PADDING + 2;

pub(super) struct ConsoleProgress {
    output: Output,
    steps: Vec<String>,
    current: usize,
    substeps: (usize, usize),
    task: Option<String>,
    context: String,
    footer_visible: bool,
    announced_step: bool,
}

impl ConsoleProgress {
    fn start(
        section: &str,
        workspace: &str,
        config_id: Option<&str>,
        steps: &[&str],
        stderr: bool,
    ) -> Result<Self> {
        let mut output = Output::new(stderr);
        write!(output, "{}", presentation::banner_text(section, stderr)).map_err(output_error)?;
        let mut view = Self {
            output,
            steps: steps.iter().map(|step| (*step).into()).collect(),
            current: 0,
            substeps: (0, 0),
            task: None,
            context: match config_id {
                Some(id) => format!("Workspace  {workspace}  ·  Config  {id}"),
                None => format!("Workspace  {workspace}"),
            },
            footer_visible: false,
            announced_step: false,
        };
        view.log(Level::Step, &view.step_text())?;
        Ok(view)
    }

    fn clear_footer(&mut self) -> io::Result<()> {
        if self.footer_visible {
            // The cursor is always at the end of the permanent output.
            queue!(self.output, Clear(ClearType::FromCursorDown))?;
            self.output.flush()?;
            self.footer_visible = false;
        }
        Ok(())
    }

    fn step_text(&self) -> String {
        let Some(phase) = self.steps.get(self.current) else {
            return format!("{} / {} complete", self.steps.len(), self.steps.len());
        };
        let mut step = format!("Step {}/{}: {phase}", self.current + 1, self.steps.len());
        if let Some(task) = &self.task {
            step.push_str(" › ");
            step.push_str(task);
        }
        step
    }

    fn select_phase(&mut self, index: usize) -> Result<()> {
        let index = index.min(self.steps.len());
        if self.current == index {
            return Ok(());
        }
        self.current = index;
        self.substeps = (0, 0);
        self.task = None;
        if index < self.steps.len() {
            self.log(Level::Step, &self.step_text())
        } else {
            self.write_update(None).map_err(output_error)
        }
    }

    fn report(&mut self, update: Update<'_>) -> Result<()> {
        match update {
            Update::Phase(label) => match self.steps.iter().position(|phase| phase == label) {
                Some(index) => self.select_phase(index),
                None => self.log(Level::Info, label),
            },
            Update::Task { label, message } => {
                self.task = Some(label.into());
                let message = if label == message {
                    label.to_owned()
                } else {
                    format!("{label} · {message}")
                };
                self.log(Level::Info, &message)
            }
            Update::Substeps { completed, total } => {
                self.substeps = (completed.min(total), total);
                self.write_update(None).map_err(output_error)
            }
            Update::TaskFinished { warning } => match (self.task.take(), warning) {
                (_, Some(message)) => self.log(Level::Warn, message),
                (Some(task), None) => self.log(Level::Info, &task),
                (None, None) => self.write_update(None).map_err(output_error),
            },
            Update::Warning(message) => self.log(Level::Warn, message),
            Update::Detail(message) | Update::Done(message) => self.log(Level::Info, message),
            Update::Finding(check) => {
                let (level, status) = match check.status.as_str() {
                    "FAIL" => (Level::Error, ""),
                    "SKIP" => (Level::Info, "Skipped · "),
                    _ => (Level::Info, ""),
                };
                self.log(level, &format!("{status}{} · {}", check.id, check.message))
            }
        }
    }

    fn log(&mut self, level: Level, message: &str) -> Result<()> {
        self.write_update(Some((level, message)))
            .map_err(output_error)
    }

    fn write_update(&mut self, entry: Option<(Level, &str)>) -> io::Result<()> {
        self.clear_footer()?;
        if let Some((level, message)) = entry {
            let step = matches!(level, Level::Step);
            if step && self.announced_step {
                writeln!(self.output)?;
            }
            let prefix = level.prefix(self.output.stderr);
            for line in message.lines() {
                let line = printable(line);
                let line = if step {
                    format::paint(&line, Tone::Bold, self.output.stderr)
                } else {
                    line
                };
                writeln!(self.output, "{prefix}{line}")?;
            }
            self.announced_step |= step;
        }
        if let Some((columns, rows)) = self.output.footer_size() {
            // Reserve room using ordinary newlines so lines leaving the screen enter
            // native scrollback. Keep the cursor at the next log line between updates.
            for _ in 0..FOOTER_ROWS {
                writeln!(self.output)?;
            }
            let width = usize::from(columns);
            let top = rows - FOOTER_ROWS;
            let step_row = top + LOG_PADDING;
            let rule_row = step_row + 2 + RULE_PADDING;
            let stderr = self.output.stderr;
            let paint = |text: &str, tone| format::paint(text, tone, stderr);
            let percent = agentenv::progress::percentage(
                self.current,
                self.steps.len(),
                self.substeps.0,
                self.substeps.1,
            );
            let bar = progress_bar(width, percent, stderr);
            let rule = paint(&"─".repeat(width), Tone::Brand);
            let context = paint(&fit(&printable(&self.context), width), Tone::Muted);
            let step = paint(&fit(&printable(&self.step_text()), width), Tone::Brand);
            queue!(
                self.output,
                MoveUp(FOOTER_ROWS),
                SavePosition,
                Clear(ClearType::FromCursorDown),
                MoveTo(0, step_row),
                crossterm::style::Print(step),
                MoveTo(0, step_row + 1),
                crossterm::style::Print(bar),
                MoveTo(0, rule_row),
                crossterm::style::Print(rule),
                MoveTo(0, rule_row + 1),
                crossterm::style::Print(context),
                RestorePosition
            )?;
            self.footer_visible = true;
        }
        self.output.flush()
    }
}

impl Drop for ConsoleProgress {
    fn drop(&mut self) {
        let _ = self.clear_footer();
    }
}

fn output_error(error: io::Error) -> agentenv::AppError {
    err(2, format!("Cannot write process output: {error}"))
}

fn printable(text: &str) -> String {
    agentenv::git_url::redact(text)
        .chars()
        .filter(|ch| !ch.is_control() || *ch == '\t')
        .collect()
}

fn fit(text: &str, width: usize) -> String {
    use ratatui::style::Style;
    use ratatui::text::Span;

    if width == 0 {
        return String::new();
    }
    let span = Span::raw(text.replace('\t', " "));
    if span.width() <= width {
        return span.content.into_owned();
    }
    let mut result = String::new();
    let mut used = 0;
    for grapheme in span.styled_graphemes(Style::default()) {
        used += Span::raw(grapheme.symbol).width();
        if used >= width {
            break;
        }
        result.push_str(grapheme.symbol);
    }
    result.push('…');
    result
}

fn progress_bar(width: usize, percent: u16, stderr: bool) -> String {
    let percent = percent.min(100);
    let count = format!("  {percent:>3}%");
    let bar_width = width.saturating_sub("Progress: ".len() + count.len());
    if bar_width == 0 {
        return fit(&format!("Progress:{count}"), width);
    }
    let filled = bar_width.saturating_mul(usize::from(percent)) / 100;
    // Box-drawing glyphs can extend into the preceding cell in some fonts.
    let gap = usize::from(filled > 0 && filled < bar_width);
    format!(
        "{} {}{}{}{count}",
        format::paint("Progress:", Tone::Brand, stderr),
        format::paint(&"█".repeat(filled), Tone::LightGray, stderr),
        " ".repeat(gap),
        format::paint(&"─".repeat(bar_width - filled - gap), Tone::Muted, stderr),
    )
}

struct Output {
    writer: Box<dyn Write>,
    stderr: bool,
    interactive: bool,
}

impl Output {
    fn new(stderr: bool) -> Self {
        let (writer, is_terminal): (Box<dyn Write>, bool) = if stderr {
            (Box::new(io::stderr()), io::stderr().is_terminal())
        } else {
            (Box::new(io::stdout()), io::stdout().is_terminal())
        };
        Self {
            writer,
            stderr,
            interactive: is_terminal && !std::env::var("TERM").is_ok_and(|term| term == "dumb"),
        }
    }

    fn footer_size(&self) -> Option<(u16, u16)> {
        self.interactive
            .then(terminal::size)?
            .ok()
            .filter(|&(width, height)| width >= 12 && height > FOOTER_ROWS)
    }
}

impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writer.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::text::Span;

    fn without_colors(text: &str) -> String {
        let mut plain = String::new();
        let mut remaining = text;
        while let Some((before, after)) = remaining.split_once("\x1b[") {
            plain.push_str(before);
            let Some((_, rest)) = after.split_once('m') else {
                return plain;
            };
            remaining = rest;
        }
        plain.push_str(remaining);
        plain
    }

    #[test]
    fn progress_bar_starts_at_the_left_edge_and_tracks_completed_steps() {
        for width in 0..100 {
            let bar = without_colors(&progress_bar(width, 50, false));
            assert!(Span::raw(&bar).width() <= width);
            if width >= 24 {
                assert!(bar.starts_with("Progress: "));
                assert!(bar.ends_with("   50%"));
                assert_eq!(Span::raw(&bar).width(), width);
                assert!(bar.contains('█'));
                assert!(bar.contains('─'));
                assert!(bar.contains("█ ─"));
                assert!(!bar.contains("█─"));
            }
        }
        let empty = without_colors(&progress_bar(40, 0, false));
        let full = without_colors(&progress_bar(40, 100, false));
        assert!(!empty.contains('█'));
        assert!(!full.contains('─'));
        assert!(full.ends_with("  100%"));
        for percent in [0, 1, 9, 10, 99, 100] {
            assert_eq!(
                Span::raw(without_colors(&progress_bar(40, percent, false))).width(),
                40
            );
        }
    }
}
