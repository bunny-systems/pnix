use std::collections::BTreeMap;
use std::env;
use std::io::{self, BufWriter, IsTerminal, Stderr, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use climax::screw::{Color, Position, Renderer, Style, Surface, terminal_width_or_default};

use crate::check::Problem;
use crate::report::{Group, Part, Row, Tone, amount};
use crate::update::Progress;

const PADDING: usize = 2;
const INDENT: usize = 2;
const SPACE: usize = 3;
const ARROW: &str = " → ";
const LONGEST_LINE: usize = 80;
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const MOST_RUNNING_SHOWN: usize = 8;
const FRAME: Duration = Duration::from_millis(80);

type Display = Option<Renderer<BufWriter<Stderr>>>;

static DISPLAY: Mutex<Display> = Mutex::new(None);
static HAS_PRINTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn print_sections(sections: &BTreeMap<Group, Vec<Row>>, summary: &str) {
    let line_width = terminal_width_or_default()
        .saturating_sub(PADDING)
        .min(LONGEST_LINE);
    let mut page = sections_page(sections, line_width);
    page.write(summary, Style::default());
    print(&page, io::stdout());
}

// Until the other side is done.
pub(crate) fn show_progress(progress: &Receiver<Progress>, start: Instant) {
    let stream = io::stderr();
    if !stream.is_terminal() {
        return;
    }
    let has_colours = has_colours(&stream);
    // In one piece, or the cursor can be seen moving while a frame is drawn.
    let renderer = Renderer::new(BufWriter::new(stream)).width(terminal_width_or_default());
    *display() = Some(renderer);
    let is_first = !HAS_PRINTED.load(Ordering::Relaxed);
    let mut running = Running::default();
    loop {
        match progress.recv_timeout(FRAME) {
            Ok(news) => running.update(news),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if !running.pins.is_empty() {
            let page = padded(&running.page(start.elapsed()), is_first);
            let mut page = if has_colours { page } else { plain(&page) };
            let last_row = page.height().saturating_sub(1);
            page.set_cursor(Position {
                row: last_row,
                col: 0,
            });
            if let Some(renderer) = display().as_mut() {
                let _ = renderer.draw_surface(page);
            }
        }
    }
    drop(clear_progress());
}

// Nothing is drawn while the result is held.
pub(crate) fn clear_progress() -> MutexGuard<'static, Display> {
    let mut display = display();
    if let Some(mut renderer) = display.take() {
        let _ = renderer.clear();
    }
    display
}

fn display() -> MutexGuard<'static, Display> {
    DISPLAY.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn print_line(text: &str) {
    let mut page = Surface::new();
    page.write(text, Style::default());
    print(&page, io::stdout());
}

pub(crate) fn print_warning(text: &str) {
    let mut page = Surface::new();
    page.write("warning:", style(Tone::Warning));
    page.write(format!(" {text}"), Style::default());
    print(&page, io::stderr());
}

pub(crate) fn print_problems(problems: &[Problem]) {
    let mut page = Surface::new();
    for Problem { headline, details } in problems {
        page.write("error:", style(Tone::Failed));
        page.write(format!(" {headline}\n"), Style::default());
        for line in details.iter().flat_map(|detail| detail.lines()) {
            page.write(format!("  {line}\n"), Style::default());
        }
        page.newline();
    }
    let count = amount(problems.len(), "error");
    page.write(format!("{count}, nothing was changed"), Style::default());
    print(&page, io::stderr());
}

#[derive(Default)]
struct Running {
    pins: Vec<String>,
    steps: BTreeMap<String, &'static str>,
    done: usize,
}

impl Running {
    fn update(&mut self, news: Progress) {
        match news {
            Progress::Planned(pins) => self.pins = pins,
            Progress::LookingUp(pin) => {
                self.steps.insert(pin, "looking up");
            }
            Progress::Downloading(pin) => {
                self.steps.insert(pin, "downloading");
            }
            Progress::Done(pin) => {
                self.steps.remove(&pin);
                self.done += 1;
            }
        }
    }

    // Always has the same height, because climax overwrites other lines if it grows.
    fn page(&self, elapsed: Duration) -> Surface {
        let mut page = Surface::new();
        let frame = elapsed.as_millis() / FRAME.as_millis();
        let spinner = SPINNER.iter().cycle().nth((frame % 10) as usize);
        page.write(spinner.unwrap_or(&""), Style::default().fg(Color::Cyan));
        let count = format!(
            " {} of {}, {:.1}s",
            self.done,
            amount(self.pins.len(), "pin"),
            elapsed.as_secs_f64()
        );
        page.write(count, Style::default());

        let step_at = INDENT + widest(self.pins.iter().map(String::as_str)) + SPACE;
        let mut steps = self.steps.iter();
        for _ in 0..self.pins.len().min(MOST_RUNNING_SHOWN) {
            page.newline();
            if let Some((pin, step)) = steps.next() {
                write_at(INDENT, pin, Style::default().bold(), &mut page);
                write_at(step_at, step, style(Tone::Old), &mut page);
            }
        }
        page
    }
}

struct Columns {
    version: usize,
    next_version: usize,
    age: usize,
    number_width: usize,
}

impl Columns {
    fn of(rows: &[&Row]) -> Columns {
        let text = |part: &Option<Part>| part.as_ref().map_or(0, |part| width(&part.text));
        let most = |width: &dyn Fn(&Row) -> usize| {
            rows.iter().map(|row| width(row)).max().unwrap_or_default()
        };
        let version = INDENT + most(&|row| width(&row.name)) + SPACE;
        let next_version = version + most(&|row| text(&row.version)) + width(ARROW);
        let age = match most(&|row| text(&row.next_version)) {
            0 => next_version,
            next_width => next_version + next_width + SPACE,
        };
        Columns {
            version,
            next_version,
            age,
            number_width: most(&|row| row.age.as_deref().map_or(0, number_width)),
        }
    }

    fn write(&self, row: &Row, page: &mut Surface) {
        write_at(INDENT, &row.name, Style::default().bold(), page);
        if let Some(version) = &row.version {
            write_at(self.version, &version.text, style(version.tone), page);
        }
        if let Some(next) = &row.next_version {
            write_at(
                self.next_version - width(ARROW),
                ARROW,
                Style::default(),
                page,
            );
            page.write(&next.text, style(next.tone));
        }
        if let Some(age) = &row.age {
            let missing = match number_width(age) {
                0 => 0,
                number => self.number_width - number,
            };
            write_at(self.age + missing, age, Style::default(), page);
        }
        if let Some(note) = &row.note {
            let column = match row.version {
                Some(_) => self.next_version,
                None => self.version,
            };
            write_at(column, &note.text, style(note.tone), page);
        }
        page.newline();
        for detail in &row.details {
            write_at(self.version + INDENT, "", Style::default(), page);
            write_parts(detail, page);
            page.newline();
        }
    }
}

fn sections_page(sections: &BTreeMap<Group, Vec<Row>>, line_width: usize) -> Surface {
    let only_named = |group: Group, row: &Row| {
        matches!(group, Group::Unchanged | Group::UpToDate) && row.details.is_empty()
    };
    let shown: Vec<&Row> = sections
        .iter()
        .flat_map(|(group, rows)| rows.iter().filter(|row| !only_named(*group, row)))
        .collect();
    let columns = Columns::of(&shown);

    let mut page = Surface::new();
    for (group, rows) in sections {
        write_parts(&[group.title()], &mut page);
        page.write(format!(" {}\n", rows.len()), style(Tone::Old));
        let (named, shown): (Vec<&Row>, Vec<&Row>) =
            rows.iter().partition(|row| only_named(*group, row));
        for row in shown {
            columns.write(row, &mut page);
        }
        write_names(&named, line_width, &mut page);
        page.newline();
    }
    page
}

fn write_names(rows: &[&Row], line_width: usize, page: &mut Surface) {
    for (index, row) in rows.iter().enumerate() {
        let is_last = index + 1 == rows.len();
        let name = format!("{}{}", row.name, if is_last { "" } else { "," });
        if index > 0 && page.current_col() + 1 + width(&name) >= line_width {
            page.newline();
        }
        let column = match page.current_col() {
            0 => INDENT,
            end => end + 1,
        };
        write_at(column, &name, style(Tone::Old), page);
    }
    if !rows.is_empty() {
        page.newline();
    }
}

fn write_at(column: usize, text: &str, style: Style, page: &mut Surface) {
    let missing = column.saturating_sub(page.current_col());
    page.write(" ".repeat(missing), Style::default());
    page.write(text, style);
}

// The `+13` of `+13 days`, so that the units are below each other.
fn number_width(age: &str) -> usize {
    match age.strip_prefix(['+', '-']) {
        Some(rest) => 1 + rest.chars().take_while(char::is_ascii_digit).count(),
        None => 0,
    }
}

fn write_parts(parts: &[Part], page: &mut Surface) {
    for Part { tone, text } in parts {
        page.write(text, style(*tone));
    }
}

fn style(tone: Tone) -> Style {
    let style = Style::default();
    match tone {
        Tone::Plain => style,
        Tone::Old => style.dim(),
        Tone::New => style.fg(Color::Green),
        Tone::Frozen => style.fg(Color::Blue),
        Tone::Failed => style.fg(Color::Red).bold(),
        Tone::Warning => style.fg(Color::Yellow).bold(),
    }
}

fn widest<'a>(texts: impl Iterator<Item = &'a str>) -> usize {
    texts.map(width).max().unwrap_or_default()
}

fn width(text: &str) -> usize {
    text.chars().count()
}

fn has_colours(stream: &impl IsTerminal) -> bool {
    stream.is_terminal() && env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
}

fn plain(page: &Surface) -> Surface {
    let mut plain = Surface::new();
    plain.write(page.plain_text(), Style::default());
    plain
}

fn padded(page: &Surface, is_first: bool) -> Surface {
    let mut padded = Surface::new();
    if is_first {
        padded.newline();
    }
    for (index, row) in page.rows().iter().enumerate() {
        if index > 0 {
            padded.newline();
        }
        if !row.is_empty() {
            padded.write(" ".repeat(PADDING), Style::default());
        }
        for cell in row.cells() {
            padded.write(&cell.text, cell.style);
        }
    }
    padded
}

// A closed pipe, such as `pnix update | head`, is no reason to fail.
fn print(page: &Surface, mut stream: impl Write + IsTerminal) {
    if stream.is_terminal() {
        let is_first = !HAS_PRINTED.swap(true, Ordering::Relaxed);
        let page = padded(page, is_first);
        let page = if has_colours(&stream) {
            page
        } else {
            plain(&page)
        };
        let _ = Renderer::new(&mut stream).draw_surface(page);
    } else {
        let _ = write!(stream, "{}", page.plain_text());
    }
    let _ = writeln!(stream);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lines_with_text_are_padded() {
        let mut page = Surface::new();
        page.write("New 1\n  foot\n\n1 pin", Style::default());
        assert_eq!(
            padded(&page, true).plain_text(),
            "\n  New 1\n    foot\n\n  1 pin"
        );
        assert_eq!(
            padded(&page, false).plain_text(),
            "  New 1\n    foot\n\n  1 pin"
        );
    }

    fn part(tone: Tone, text: &str) -> Option<Part> {
        Some(Part {
            tone,
            text: text.to_owned(),
        })
    }

    fn row(name: &str, version: &str) -> Row {
        Row {
            name: name.to_owned(),
            version: part(Tone::Plain, version),
            next_version: None,
            age: None,
            note: None,
            details: Vec::new(),
        }
    }

    fn updated(name: &str, from: &str, to: &str, age: &str) -> Row {
        Row {
            next_version: part(Tone::New, to),
            age: Some(age.to_owned()),
            ..row(name, from)
        }
    }

    fn detail(text: &str) -> Vec<Vec<Part>> {
        vec![part(Tone::Plain, text).into_iter().collect()]
    }

    #[test]
    fn all_sections_share_their_columns() {
        let sections = BTreeMap::from([
            (
                Group::Updated,
                vec![
                    Row {
                        details: detail("patch 1 changed (pull/123)"),
                        ..updated("hyprland", "f8f9425", "5e21432", "+8 days")
                    },
                    Row {
                        note: part(Tone::New, "patches changed"),
                        ..row("nh", "fd7e14d")
                    },
                    updated("tangled", "1.19.0", "1.20.2", "+21 days"),
                ],
            ),
            (
                Group::New,
                vec![Row {
                    age: Some("2026-12-27".to_owned()),
                    ..row("niri", "4e1f0aa")
                }],
            ),
            (
                Group::Unchanged,
                vec![
                    row("a-rather-long-name", "8eca3aa"),
                    row("halley", "8424d67"),
                    Row {
                        details: detail("warning"),
                        ..row("moving", "031cadb")
                    },
                ],
            ),
            (
                Group::Failed,
                vec![
                    Row {
                        version: None,
                        note: part(Tone::Plain, "no answer"),
                        ..row("foot", "")
                    },
                    Row {
                        note: part(Tone::Plain, "no answer"),
                        ..row("river", "fb9a580")
                    },
                ],
            ),
        ]);
        assert_eq!(
            sections_page(&sections, 80).plain_text(),
            "\
Updated 3
  hyprland   f8f9425 → 5e21432    +8 days
               patch 1 changed (pull/123)
  nh         fd7e14d   patches changed
  tangled    1.19.0  → 1.20.2    +21 days

New 1
  niri       4e1f0aa             2026-12-27

Unchanged 3
  moving     031cadb
               warning
  a-rather-long-name, halley

Failed 2
  foot       no answer
  river      fb9a580   no answer

"
        );
    }

    #[test]
    fn many_names_need_several_lines() {
        let rows = ["autolith", "disko", "finix", "hjem"].map(|name| row(name, "1"));
        let sections = BTreeMap::from([(Group::Unchanged, rows.into())]);
        assert_eq!(
            sections_page(&sections, 20).plain_text(),
            "Unchanged 4\n  autolith, disko,\n  finix, hjem\n\n"
        );
    }

    #[test]
    fn the_progress_never_changes_its_height() {
        let pins: Vec<String> = ["foot", "river", "umbriel"].map(str::to_owned).into();
        let mut running = Running::default();
        running.update(Progress::Planned(pins));
        let mut page_after = |news: Progress| {
            running.update(news);
            running.page(Duration::from_millis(1600)).plain_text()
        };
        assert_eq!(
            page_after(Progress::LookingUp("river".to_owned())),
            "⠋ 0 of 3 pins, 1.6s\n  river     looking up\n\n"
        );
        assert_eq!(
            page_after(Progress::Downloading("foot".to_owned())),
            "⠋ 0 of 3 pins, 1.6s\n  foot      downloading\n  river     looking up\n"
        );
        assert_eq!(
            page_after(Progress::Done("river".to_owned())),
            "⠋ 1 of 3 pins, 1.6s\n  foot      downloading\n\n"
        );
    }

    #[test]
    fn the_progress_stays_small_with_many_pins() {
        let pins: Vec<String> = (10..30).map(|number| format!("pin-{number}")).collect();
        let mut running = Running::default();
        running.update(Progress::Planned(pins.clone()));
        for pin in pins {
            running.update(Progress::LookingUp(pin));
        }
        let page = running.page(Duration::ZERO).plain_text();
        assert_eq!(page.lines().count(), 1 + MOST_RUNNING_SHOWN);
    }
}
