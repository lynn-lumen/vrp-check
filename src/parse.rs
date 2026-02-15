use std::{ops::Deref, range::Range, str::FromStr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    start: Position,
    end: Position,
}
impl Span {
    const DETACHED: Self = Self {
        start: Position::new(usize::MAX, usize::MAX),
        end: Position::new(usize::MAX, usize::MAX),
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    line: usize,
    column: usize,
}
impl Position {
    const fn new(line: usize, column: usize) -> Self {
        Self { line, column }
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

    pub fn value(self) -> T {
        self.value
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
pub struct Layout {
    source: String,
    lines: Vec<Range<usize>>,
}
impl Layout {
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
}
