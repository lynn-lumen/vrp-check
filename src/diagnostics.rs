use std::io::Write;

use owo_colors::OwoColorize;

use crate::parsing::{Line, SourceLayout, Span};

pub enum Severity {
    Error,
    Warning,
}
impl Severity {
    fn write(&self, writer: impl Write) -> std::io::Result<()> {
        match self {
            Severity::Error => self.write_color(writer, "error:"),
            Severity::Warning => self.write_color(writer, "warning:"),
        }
    }
    fn write_color(&self, mut writer: impl Write, text: &str) -> std::io::Result<()> {
        match self {
            Severity::Error => write!(&mut writer, "{}", text.red().bold()),
            Severity::Warning => write!(&mut writer, "{}", text.yellow().bold()),
        }
    }
}

pub fn write_diagnostic_detatched(
    writer: impl Write,
    severity: Severity,
    message: &str,
) -> std::io::Result<()> {
    let layout = SourceLayout::default();
    write_diagnostic_at_spans(writer, &layout, severity, message, &[])
}
pub fn write_diagnostic_at(
    writer: impl Write,
    layout: &SourceLayout,
    severity: Severity,
    message: &str,
    span: Span,
) -> std::io::Result<()> {
    write_diagnostic_at_spans(writer, layout, severity, message, &[span])
}
pub fn write_diagnostic_at_spans(
    mut writer: impl Write,
    layout: &SourceLayout,
    severity: Severity,
    message: &str,
    spans: &[Span],
) -> std::io::Result<()> {
    // message
    severity.write(&mut writer)?;
    writeln!(&mut writer, " {}", message.bold())?;
    if spans.is_empty() {
        return writeln!(writer);
    }

    // source link
    let line_number_size = line_number_size(spans);
    if let Some(s) = layout.diagnostic_link(spans[0]) {
        writeln!(
            writer,
            "{}{} {}",
            String::from_iter(std::iter::repeat_n(' ', line_number_size)),
            "-->".bright_cyan(),
            s.bright_cyan()
        )?;
    }

    // snippet
    let mut spans = spans.to_vec();
    spans.sort();
    let mut prev_line = None;
    for line in spans.chunk_by(|s1, s2| s1.line() == s2.line()) {
        let line_number = line[0].line();
        if let Some(prev) = prev_line {
            match line_number.abs_diff(prev) {
                0 | 1 => (),
                2 => write_line(&mut writer, line_number_size, prev.offset(1), layout)?,
                _ => ellipses(&mut writer, line_number_size)?,
            }
        }
        prev_line = Some(line_number);
        write_line(&mut writer, line_number_size, Some(line_number), layout)?;

        line_start(&mut writer, line_number_size, None)?;
        severity.write_color(&mut writer, &squiggles(line))?;
        writeln!(&mut writer)?;
    }

    writeln!(writer)
}

fn line_number_size(spans: &[Span]) -> usize {
    let max_line_number = spans
        .iter()
        .map(|s| s.line())
        .max()
        .unwrap_or(Line::from(0));
    max_line_number
        .offset(1)
        .unwrap_or(max_line_number)
        .to_string()
        .len()
        .max(2)
}

fn write_line(
    mut writer: impl Write,
    line_number_size: usize,
    line_number: Option<Line>,
    source: &SourceLayout,
) -> std::io::Result<()> {
    line_start(&mut writer, line_number_size, line_number)?;
    if let Some(line_number) = line_number
        && let Some(line) = source.get_line(line_number)
    {
        writeln!(writer, "{}", line)
    } else {
        writeln!(writer)
    }
}

fn line_start(
    mut writer: impl Write,
    line_number_size: usize,
    line_number: Option<Line>,
) -> std::io::Result<()> {
    let line_number = line_number
        .as_ref()
        .map(Line::to_string)
        .unwrap_or_default();
    let white_space = String::from_iter(std::iter::repeat_n(
        ' ',
        line_number_size - line_number.len(),
    ));
    write!(
        writer,
        "{}{} {} ",
        white_space,
        line_number.bright_cyan(),
        '|'.bright_cyan()
    )
}
fn ellipses(mut writer: impl Write, line_number_size: usize) -> std::io::Result<()> {
    let white_space = String::from_iter(std::iter::repeat_n(' ', line_number_size));
    write!(writer, "{}{} ", white_space, "...".bright_cyan())
}

fn squiggles(spans: &[Span]) -> String {
    let mut squiggles = String::new();
    let mut offset = 0;
    for s in spans {
        let s = s.squiggles();
        squiggles.push_str(&s[offset..]);
        offset = s.len();
    }
    squiggles
}
