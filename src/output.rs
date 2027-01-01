use std::env;
use std::io::{self, IsTerminal, Write};

use climax::screw::{Color, Renderer, Style, Surface};

use crate::check::Problem;
use crate::report::{Part, Row, Tone, amount};

const SPACE: usize = 3;

pub(crate) fn print_rows(rows: &[Row], summary: &str) {
    let mut page = Surface::new();
    write_rows(rows, &mut page);
    page.newline();
    page.write(summary, Style::default());
    print(&page, io::stdout());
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

fn write_rows(rows: &[Row], page: &mut Surface) {
    let name_width = widest(rows.iter().map(|row| row.name.as_str()));
    let states = rows.iter().filter(|row| row.age.is_some()).map(state_width);
    let all_states = states.max().unwrap_or_default();

    for row in rows {
        page.write(&row.name, Style::default().bold());
        page.write(
            " ".repeat(name_width - width(&row.name) + SPACE),
            Style::default(),
        );
        write_parts(&row.state, page);
        if let Some(age) = &row.age {
            page.write(
                " ".repeat(all_states - state_width(row) + SPACE),
                Style::default(),
            );
            page.write(age, Style::default());
        }
        page.newline();
        for detail in &row.details {
            page.write(" ".repeat(name_width + SPACE), Style::default());
            write_parts(detail, page);
            page.newline();
        }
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

fn state_width(row: &Row) -> usize {
    row.state.iter().map(|part| width(&part.text)).sum()
}

fn widest<'a>(texts: impl Iterator<Item = &'a str>) -> usize {
    texts.map(width).max().unwrap_or_default()
}

fn width(text: &str) -> usize {
    text.chars().count()
}

// A closed pipe, such as `pnix update | head`, is no reason to fail.
fn print(page: &Surface, mut stream: impl Write + IsTerminal) {
    let has_colours =
        stream.is_terminal() && env::var_os("NO_COLOR").is_none_or(|value| value.is_empty());
    if has_colours {
        let _ = Renderer::new(&mut stream).draw_surface(page.clone());
    } else {
        let _ = write!(stream, "{}", page.plain_text());
    }
    let _ = writeln!(stream);
}
