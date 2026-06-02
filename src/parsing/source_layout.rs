use std::{fs::File, io::Write, path::PathBuf, range::Range};

use crate::parsing::{Line, Loc, Position, Span};

#[derive(Debug)]
struct CachedFile {
    path: PathBuf,
    file: File,
}
impl CachedFile {
    fn new(path: PathBuf) -> std::io::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        };
        let file = std::fs::File::create(&path)?;
        Ok(Self { path, file })
    }
    pub fn write_line(&mut self, line: &str) {
        let _ = writeln!(self.file, "{line}");
    }
}

#[derive(Debug, Default)]
pub struct SourceLayout {
    file: Option<CachedFile>,
    source: String,
    lines: Vec<Range<usize>>,
}
impl SourceLayout {
    pub fn new(source: &str) -> Self {
        let mut me = Self::default();
        for line in source.lines() {
            me.push_line(line);
        }
        me
    }

    pub fn set_source_file(&mut self, path: PathBuf) -> std::io::Result<()> {
        self.file = Some(CachedFile::new(path)?);
        Ok(())
    }

    pub fn push_line(&mut self, line: &str) {
        if let Some(file) = &mut self.file {
            file.write_line(line);
        };
        if !self.source.is_empty() {
            self.source.push('\n');
        }
        self.lines.push(Range {
            start: self.source.len(),
            end: self.source.len() + line.len(),
        });
        self.source.push_str(line);
    }
    pub fn iter_lines_from(&self, start_line: Line) -> impl Iterator<Item = Loc<&str>> {
        self.lines
            .iter()
            .enumerate()
            .skip(start_line.0)
            .map(|(line_num, range)| {
                let line = if range.is_empty() {
                    ""
                } else {
                    &self.source[*range]
                };
                let span = Span {
                    start: Position::new(line_num, 0),
                    end: Position::new(line_num, line.len()),
                };
                Loc { value: line, span }
            })
    }

    pub fn last_line(&self) -> Line {
        Line::from(self.lines.len().saturating_sub(1))
    }

    pub fn end(&self) -> Span {
        let pos = self
            .lines
            .last()
            .map(|l| Position::new(self.lines.len() - 1, l.end.saturating_sub(1)))
            .unwrap_or(Position {
                line: Line(0),
                column: 0,
            });
        Span {
            start: pos,
            end: pos,
        }
    }

    pub fn diagnostic_link(&self, span: Span) -> Option<String> {
        self.file.as_ref().map(|f| {
            format!(
                "{}:{}:{}",
                f.path.to_string_lossy(),
                span.start.line,
                span.start.column + 1
            )
        })
    }

    pub fn get_line(&self, line_number: Line) -> Option<&str> {
        self.lines
            .get(line_number.0)
            .map(|range| &self.source[*range])
    }

    pub fn last_line_loc(&self) -> Loc<&str> {
        self.iter_lines_from(self.last_line()).last().unwrap()
    }

    pub fn as_str(&self) -> &str {
        &self.source
    }

    pub fn total_line_count(&self) -> usize {
        self.lines.len()
    }
}
