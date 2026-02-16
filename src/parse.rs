use std::{cmp::Ordering, fmt::Display, ops::Deref, range::Range, str::FromStr};

use owo_colors::OwoColorize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    start: Position,
    end: Position,
}
impl Span {
    const DETACHED: Self = Self {
        start: Position {
            line: Line(usize::MAX),
            column: usize::MAX,
        },
        end: Position {
            line: Line(usize::MAX),
            column: usize::MAX,
        },
    };

    pub fn union(&self, other: Self) -> Self {
        Self {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }

    fn len(&self) -> usize {
        (self.end.column - self.start.column).max(1)
    }

    fn squiggles(&self) -> String {
        format!(
            "{}{}",
            String::from_iter(std::iter::repeat_n(' ', self.start.column)),
            String::from_iter(std::iter::repeat_n('^', self.len())),
        )
    }
    fn centered(&self, text: &str) -> String {
        let start = (self.end.column + self.start.column).saturating_sub(text.len()) / 2;
        format!(
            "{}{}",
            String::from_iter(std::iter::repeat_n(' ', start)),
            text
        )
    }
}
impl PartialOrd for Span {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Span {
    fn cmp(&self, other: &Self) -> Ordering {
        match self.start.cmp(&other.start) {
            Ordering::Equal => self.end.cmp(&other.end),
            ord => ord,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Line(usize);
impl From<usize> for Line {
    fn from(value: usize) -> Self {
        Self(value)
    }
}
impl Display for Line {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (self.0 + 1).fmt(f)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    line: Line,
    column: usize,
}
impl Position {
    fn new(line: impl Into<Line>, column: usize) -> Self {
        Self {
            line: line.into(),
            column,
        }
    }
}
impl PartialOrd for Position {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Position {
    fn cmp(&self, other: &Self) -> Ordering {
        match self.line.cmp(&other.line) {
            Ordering::Equal => self.column.cmp(&other.column),
            ord => ord,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Loc<T> {
    value: T,
    span: Span,
}
impl<T> Loc<T> {
    pub fn new(value: T, span: Span) -> Self {
        Self { value, span }
    }

    pub fn replace<S>(&self, new_value: S) -> Loc<S> {
        Loc {
            value: new_value,
            span: self.span,
        }
    }

    pub fn map<S>(self, f: impl FnOnce(T) -> S) -> Loc<S> {
        Loc {
            value: f(self.value),
            span: self.span,
        }
    }

    pub fn detached(value: T) -> Self {
        Loc {
            value,
            span: Span::DETACHED,
        }
    }

    pub fn end(&self) -> Span {
        Span {
            start: self.span.end,
            end: self.span.end,
        }
    }

    pub fn span(&self) -> Span {
        self.span
    }
}
impl<T> Deref for Loc<T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}
impl Loc<&str> {
    pub fn tokens(&self) -> impl Iterator<Item = Self> {
        self.value.split_ascii_whitespace().map(|t| {
            let range: Range<usize> = self.value.substr_range(t).unwrap().into();
            Self {
                value: t,
                span: Span {
                    start: Position::new(
                        self.span.start.line,
                        self.span.start.column + range.start,
                    ),
                    end: Position::new(self.span.start.line, self.span.start.column + range.end),
                },
            }
        })
    }

    pub fn parse<T: FromStr>(&self) -> Result<Loc<T>, Loc<T::Err>> {
        match self.value.parse() {
            Ok(value) => Ok(Loc {
                value,
                span: self.span,
            }),
            Err(err) => Err(Loc {
                value: err,
                span: self.span,
            }),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SourceLayout {
    source: String,
    lines: Vec<Range<usize>>,
}
impl SourceLayout {
    pub fn new(source: String) -> Self {
        let lines = source
            .lines()
            .map(|l| source.substr_range(l).unwrap().into())
            .collect();
        Self { source, lines }
    }

    pub fn lines(&self) -> impl Iterator<Item = Loc<&str>> {
        self.lines.iter().enumerate().map(|(line_num, range)| {
            let line = &self.source[*range];
            let span = Span {
                start: Position::new(line_num, 0),
                end: Position::new(line_num, line.len()),
            };
            Loc { value: line, span }
        })
    }

    fn line(&self, line_number: Line) -> &str {
        &self.source[self.lines[line_number.0]]
    }

    pub fn print_diagnostic_warning<T: ToString>(&self, warning: &Loc<T>) {
        self.print_warning_at(warning.deref(), warning.span());
    }

    pub fn print_warning_at<T: ToString>(&self, warning: &T, span: Span) {
        self.print_warning_at_spans(warning, std::iter::once(span));
    }

    pub fn print_warning_at_spans<T: ToString>(
        &self,
        warning: &T,
        span: impl Iterator<Item = Span>,
    ) {
        self.print_diagnostic(DiagnosticKind::Warning, &warning.to_string(), span);
    }

    pub fn print_diagnostic_error<T: ToString>(&self, error: &Loc<T>) {
        self.print_error_at(error.deref(), error.span());
    }

    pub fn print_error_at<T: ToString>(&self, error: &T, span: Span) {
        self.print_error_at_spans(error, std::iter::once(span));
    }

    pub fn print_error_at_spans<T: ToString>(&self, error: &T, span: impl Iterator<Item = Span>) {
        self.print_diagnostic(DiagnosticKind::Error, &error.to_string(), span);
    }

    fn print_diagnostic(&self, kind: DiagnosticKind, msg: &str, spans: impl Iterator<Item = Span>) {
        kind.print();
        println!(" {}", msg.bold());
        // println!(
        //     "{}{} read from std out",
        //     String::from_iter(std::iter::repeat_n(' ', line_number_len,)),
        //     "-->".bright_cyan(),
        // );

        let mut spans: Vec<_> = spans.collect();
        spans.sort();
        if spans.is_empty() {
            println!();
            return;
        }

        let max_line_number = max_line_number(&spans);
        let line_number_len = (max_line_number.0 + 1).to_string().len().max(2);
        self.print_line(line_number_len, None);
        let mut prev_line: Option<Line> = None;
        for line in spans.chunk_by(|a, b| a.start.line == b.start.line) {
            let line_number = line[0].start.line;
            if let Some(prev) = prev_line {
                match line_number.0 - prev.0 {
                    0 | 1 => (),
                    2 => self.print_line(line_number_len, Some(Line(prev.0 + 1))),
                    _ => Self::print_ellipses(line_number_len),
                }
            }
            prev_line = Some(line_number);
            self.print_line(line_number_len, Some(line_number));

            Self::print_line_start(line_number_len, None);
            kind.print_color(&squiggles(line));
        }
        println!("\n");
    }
    fn print_line(&self, line_number_len: usize, line_number: Option<Line>) {
        let content = line_number
            .and_then(|n| (n.0 < self.lines.len()).then_some(self.line(n)))
            .unwrap_or_default();
        Self::print_line_start(line_number_len, line_number);
        println!("{content}");
    }
    fn print_line_start(line_number_len: usize, line_number: Option<Line>) {
        let line_number = line_number.map(|n| n.to_string()).unwrap_or_default();
        let start_padding = String::from_iter(std::iter::repeat_n(
            ' ',
            line_number_len - line_number.len(),
        ));
        print!(
            "{start_padding}{} {} ",
            line_number.bright_cyan(),
            "|".bright_cyan(),
        );
    }
    fn print_ellipses(line_number_len: usize) {
        let start_padding = String::from_iter(std::iter::repeat_n(' ', line_number_len - 2));
        println!("{}{}", start_padding, "...".bright_cyan());
    }
}

enum DiagnosticKind {
    Error,
    Warning,
}
impl DiagnosticKind {
    fn print(&self) {
        match self {
            DiagnosticKind::Error => self.print_color("error:"),
            DiagnosticKind::Warning => self.print_color("warning:"),
        }
    }
    fn print_color(&self, text: &str) {
        match self {
            DiagnosticKind::Error => print!("{}", text.red().bold()),
            DiagnosticKind::Warning => print!("{}", text.yellow().bold()),
        }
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
