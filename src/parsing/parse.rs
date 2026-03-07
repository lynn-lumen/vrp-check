use std::{io::Write, range::Range};

use owo_colors::OwoColorize;

use crate::diagnostics::Severity;
use crate::parsing::{Line, Loc, Position, Span};

#[derive(Debug, Clone)]
pub struct SourceLayout {
    offset: usize,
    source: String,
    lines: Vec<Range<usize>>,
}
impl SourceLayout {
    #[allow(unused)]
    pub fn new(source: String) -> Self {
        Self::new_with_offset(source, 0)
    }
    pub fn new_with_offset(source: String, offset: usize) -> Self {
        let mut lines: Vec<Range<usize>> = source
            .lines()
            .map(|l| source.substr_range(l).unwrap().into())
            .collect();
        if lines.is_empty() {
            lines.push(std::range::Range { start: 0, end: 0 });
        }

        Self {
            source,
            lines,
            offset,
        }
    }

    pub fn lines(&self) -> impl Iterator<Item = Loc<&str>> {
        self.lines.iter().enumerate().map(|(line_num, range)| {
            let line = if range.is_empty() {
                ""
            } else {
                &self.source[*range]
            };
            let span = Span {
                start: Position::new(self.offset + line_num, 0),
                end: Position::new(self.offset + line_num, line.len()),
            };
            Loc { value: line, span }
        })
    }

    pub fn end(&self) -> Span {
        let line = self.lines.len() - 1;
        let column = self.lines[line].end;
        Span {
            start: Position::new(self.offset + line, column),
            end: Position::new(self.offset + line, column),
        }
    }

    fn line_range(&self) -> Range<usize> {
        Range {
            start: self.offset,
            end: self.offset + self.lines.len(),
        }
    }

    fn line(&self, line_number: Line) -> &str {
        &self.source[self.lines[line_number.0 - self.offset]]
    }

    #[allow(unused)]
    pub fn write_diagnostic(
        &self,
        writer: impl Write,
        severity: Severity,
        message: &str,
    ) -> std::io::Result<()> {
        self.write_diagnostic_at_spans(writer, severity, message, std::iter::empty())
    }
    pub fn write_diagnostic_at(
        &self,
        writer: impl Write,
        severity: Severity,
        message: &str,
        span: Span,
    ) -> std::io::Result<()> {
        self.write_diagnostic_at_spans(writer, severity, message, std::iter::once(span))
    }
    pub fn write_diagnostic_at_spans(
        &self,
        mut writer: impl Write,
        severity: Severity,
        message: &str,
        spans: impl Iterator<Item = Span>,
    ) -> std::io::Result<()> {
        // severity.write(&mut writer)?;
        writeln!(&mut writer, " {}", message.bold())?;
        // println!(
        //     "{}{} read from std out",
        //     String::from_iter(std::iter::repeat_n(' ', line_number_len,)),
        //     "-->".bright_cyan(),
        // );

        let mut spans: Vec<_> = spans.collect();
        spans.sort();
        if spans.is_empty() {
            writeln!(&mut writer)?;
            return Ok(());
        }

        let max_line_number = max_line_number(&spans);
        let line_number_len = max_line_number
            .0
            .checked_add(1)
            .unwrap_or(max_line_number.0)
            .to_string()
            .len()
            .max(2);
        self.write_line(&mut writer, line_number_len, None)?;
        let mut prev_line: Option<Line> = None;
        for line in spans.chunk_by(|a, b| a.start.line == b.start.line) {
            let line_number = line[0].start.line;
            if let Some(prev) = prev_line {
                match line_number.0 - prev.0 {
                    0 | 1 => (),
                    2 => self.write_line(&mut writer, line_number_len, Some(Line(prev.0 + 1)))?,
                    _ => Self::write_ellipses(&mut writer, line_number_len)?,
                }
            }
            prev_line = Some(line_number);
            self.write_line(&mut writer, line_number_len, Some(line_number))?;

            Self::write_line_start(&mut writer, line_number_len, None)?;
            // severity.write_color(&mut writer, &squiggles(line))?;
            writeln!(&mut writer)?;
        }
        writeln!(&mut writer)
    }
    fn write_line(
        &self,
        mut writer: impl Write,
        line_number_len: usize,
        line_number: Option<Line>,
    ) -> std::io::Result<()> {
        let content = line_number
            .and_then(|n| self.line_range().contains(&n.0).then_some(self.line(n)))
            .unwrap_or_default();
        Self::write_line_start(&mut writer, line_number_len, line_number)?;
        writeln!(&mut writer, "{content}")
    }
    fn write_line_start(
        mut writer: impl Write,
        line_number_len: usize,
        line_number: Option<Line>,
    ) -> std::io::Result<()> {
        let line_number = line_number.map(|n| n.to_string()).unwrap_or_default();
        let start_padding = String::from_iter(std::iter::repeat_n(
            ' ',
            line_number_len - line_number.len(),
        ));
        write!(
            &mut writer,
            "{start_padding}{} {} ",
            line_number.bright_cyan(),
            "|".bright_cyan(),
        )
    }
    fn write_ellipses(mut writer: impl Write, line_number_len: usize) -> std::io::Result<()> {
        let start_padding = String::from_iter(std::iter::repeat_n(' ', line_number_len - 2));
        writeln!(&mut writer, "{}{}", start_padding, "...".bright_cyan())
    }
}

fn max_line_number(spans: &[Span]) -> Line {
    spans.iter().map(|s| s.start.line).max().unwrap()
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
