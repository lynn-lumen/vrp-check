use std::{cmp::Ordering, fmt::Display, io::Write, ops::Deref, range::Range, str::FromStr};

mod parse;
mod source_layout;

use owo_colors::OwoColorize;
pub use parse::*;
pub use source_layout::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    start: Position,
    end: Position,
}
impl Span {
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
pub struct Line(usize);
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
