// SPDX-License-Identifier: Apache-2.0

//! Built-in STEP Part 21 syntax and reference self-check (D-028, N7).

use std::collections::BTreeMap;
use std::str::CharIndices;

use crate::error::StepError;
use crate::writer::MAX_LIST_DEPTH;

/// Counts reported by a successful [`self_check`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelfCheckReport {
    /// Number of entities parsed in the `HEADER` section.
    pub header_entities: usize,
    /// Number of `#`-numbered entities parsed in the `DATA` section.
    pub data_entities: usize,
    /// Number of `#n` reference occurrences in header and data sections.
    pub references: usize,
    /// Number of real literals parsed (all with a decimal point).
    pub reals: usize,
}

/// Re-reads STEP Part 21 text and validates its syntax, real literals and
/// entity references (D-028, N7).
///
/// The parser accepts the exchange preamble, `HEADER` and `DATA` sections,
/// and footer emitted by [`crate::StepWriter`], with Part 21 argument values
/// (finite reals with a decimal point, integers, quoted strings with doubled
/// apostrophes, `.ENUM.` literals, `#n` references, parenthesized lists, `$`
/// and `*`). It also accepts complex entity instances written as
/// `#id=(KEYWORD(args) ...);` and typed argument values such as
/// `LENGTH_MEASURE(1.0E-3)` (D-029, N8). Forward references are accepted;
/// after parsing, every reference must resolve to a `DATA` entity. Lists and
/// typed wrappers may nest at most [`MAX_LIST_DEPTH`] levels.
///
/// This is a self-check for our own output, not a general STEP importer: it
/// does not decode string escape directives, interpret comments, validate
/// entity-specific argument schemas or check geometry.
///
/// # Errors
///
/// Returns a typed [`StepError`] with line/column context for the first
/// syntax error, invalid number/ID, duplicate ID, excessive nesting or
/// unresolved reference.
pub fn self_check(text: &str) -> Result<SelfCheckReport, StepError> {
    Parser::new(text).parse_file()
}

struct Reference {
    id: u32,
    line: usize,
    column: usize,
}

struct Parser<'a> {
    chars: std::iter::Peekable<CharIndices<'a>>,
    line: usize,
    column: usize,
    reals: usize,
    references: Vec<Reference>,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            chars: text.char_indices().peekable(),
            line: 1,
            column: 1,
            reals: 0,
            references: Vec::new(),
        }
    }

    fn parse_file(mut self) -> Result<SelfCheckReport, StepError> {
        self.expect_literal("ISO-10303-21")?;
        self.expect_punct(';', "';'")?;
        self.expect_literal("HEADER")?;
        self.expect_punct(';', "';'")?;
        let header_entities = self.parse_header()?;
        self.expect_literal("DATA")?;
        self.expect_punct(';', "';'")?;
        let mut data_ids = BTreeMap::new();
        let data_entities = self.parse_data(&mut data_ids)?;
        self.expect_literal("END-ISO-10303-21")?;
        self.expect_punct(';', "';'")?;
        self.skip_ws();
        if self.peek().is_some() {
            return Err(self.syntax("end of file"));
        }
        for reference in &self.references {
            if !data_ids.contains_key(&reference.id) {
                return Err(StepError::UnresolvedReference {
                    id: reference.id,
                    line: reference.line,
                    column: reference.column,
                });
            }
        }
        Ok(SelfCheckReport {
            header_entities,
            data_entities,
            references: self.references.len(),
            reals: self.reals,
        })
    }

    fn parse_header(&mut self) -> Result<usize, StepError> {
        let mut count = 0;
        loop {
            self.skip_ws();
            let name = self.parse_keyword()?;
            if name == "ENDSEC" {
                self.expect_punct(';', "';'")?;
                return Ok(count);
            }
            self.parse_arguments(0)?;
            self.expect_punct(';', "';'")?;
            count += 1;
        }
    }

    fn parse_data(&mut self, ids: &mut BTreeMap<u32, usize>) -> Result<usize, StepError> {
        let mut count = 0;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('#') => {
                    let line = self.line;
                    let column = self.column;
                    self.bump();
                    let id = self.parse_entity_number(line, column)?;
                    if let Some(first_line) = ids.insert(id, line) {
                        return Err(StepError::DuplicateEntityId {
                            id,
                            first_line,
                            line,
                        });
                    }
                    self.expect_punct('=', "'='")?;
                    self.skip_ws();
                    if self.peek() == Some('(') {
                        self.parse_complex_instance()?;
                    } else {
                        let _type_name = self.parse_keyword()?;
                        self.parse_arguments(0)?;
                    }
                    self.expect_punct(';', "';'")?;
                    count += 1;
                }
                Some(ch) if ch.is_ascii_uppercase() => {
                    let line = self.line;
                    let column = self.column;
                    let name = self.parse_keyword()?;
                    if name == "ENDSEC" {
                        self.expect_punct(';', "';'")?;
                        return Ok(count);
                    }
                    return Err(StepError::Syntax {
                        line,
                        column,
                        expected: "'#' data entity or ENDSEC",
                    });
                }
                _ => return Err(self.syntax("'#' data entity or ENDSEC")),
            }
        }
    }

    fn parse_arguments(&mut self, depth: usize) -> Result<(), StepError> {
        self.expect_punct('(', "'('")?;
        self.skip_ws();
        if self.peek() == Some(')') {
            self.bump();
            return Ok(());
        }
        loop {
            self.parse_value(depth)?;
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.bump();
                }
                Some(')') => {
                    self.bump();
                    return Ok(());
                }
                _ => return Err(self.syntax("',' or ')'")),
            }
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<(), StepError> {
        self.skip_ws();
        match self.peek() {
            Some('(') => self.parse_list(depth),
            Some('\'') => self.parse_string(),
            Some('#') => {
                let line = self.line;
                let column = self.column;
                self.bump();
                let id = self.parse_entity_number(line, column)?;
                self.references.push(Reference { id, line, column });
                Ok(())
            }
            Some('.') => self.parse_enumeration(),
            Some('$' | '*') => {
                self.bump();
                Ok(())
            }
            Some(ch) if ch == '+' || ch == '-' || ch.is_ascii_digit() => self.parse_number(),
            Some(ch) if ch.is_ascii_uppercase() => self.parse_typed_value(depth),
            _ => Err(self.syntax("argument value")),
        }
    }

    fn parse_complex_instance(&mut self) -> Result<(), StepError> {
        self.expect_punct('(', "'('")?;
        let mut parts = 0_usize;
        loop {
            self.skip_ws();
            if self.peek() == Some(')') {
                if parts == 0 {
                    return Err(self.syntax("complex entity part"));
                }
                self.bump();
                return Ok(());
            }
            let _keyword = self.parse_keyword()?;
            self.parse_arguments(0)?;
            parts = parts.saturating_add(1);
        }
    }

    fn parse_typed_value(&mut self, depth: usize) -> Result<(), StepError> {
        let next_depth = depth.saturating_add(1);
        if depth >= MAX_LIST_DEPTH {
            return Err(StepError::NestingTooDeep {
                depth: next_depth,
                max: MAX_LIST_DEPTH,
            });
        }
        let _type_name = self.parse_keyword()?;
        self.expect_punct('(', "'('")?;
        self.parse_value(next_depth)?;
        self.expect_punct(')', "')'")?;
        Ok(())
    }

    fn parse_list(&mut self, depth: usize) -> Result<(), StepError> {
        let next_depth = depth.saturating_add(1);
        if depth >= MAX_LIST_DEPTH {
            return Err(StepError::NestingTooDeep {
                depth: next_depth,
                max: MAX_LIST_DEPTH,
            });
        }
        self.expect_punct('(', "'('")?;
        self.skip_ws();
        if self.peek() == Some(')') {
            self.bump();
            return Ok(());
        }
        loop {
            self.parse_value(next_depth)?;
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.bump();
                }
                Some(')') => {
                    self.bump();
                    return Ok(());
                }
                _ => return Err(self.syntax("',' or ')'")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<(), StepError> {
        let line = self.line;
        let column = self.column;
        self.bump();
        loop {
            match self.bump() {
                None | Some('\n' | '\r') => {
                    return Err(StepError::UnterminatedString { line, column });
                }
                Some('\'') => {
                    if self.peek() == Some('\'') {
                        self.bump();
                    } else {
                        return Ok(());
                    }
                }
                Some(_) => {}
            }
        }
    }

    fn parse_enumeration(&mut self) -> Result<(), StepError> {
        self.bump();
        let Some(first) = self.peek().filter(char::is_ascii_uppercase) else {
            return Err(self.syntax("uppercase enumeration literal"));
        };
        self.bump();
        let mut value = String::new();
        value.push(first);
        while let Some(ch) = self.peek() {
            if ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_' {
                value.push(ch);
                self.bump();
            } else {
                break;
            }
        }
        if self.peek() != Some('.') {
            return Err(self.syntax("'.' ending enumeration literal"));
        }
        self.bump();
        Ok(())
    }

    fn parse_number(&mut self) -> Result<(), StepError> {
        let line = self.line;
        let column = self.column;
        let mut token = String::new();
        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() || matches!(ch, '.' | '+' | '-' | 'e' | 'E') {
                token.push(ch);
                self.bump();
            } else {
                break;
            }
        }
        let has_dot = token.contains('.');
        let has_exponent = token.contains(['e', 'E']);
        if has_dot || has_exponent {
            if !has_dot {
                return Err(StepError::RealMissingDecimalPoint {
                    line,
                    column,
                    text: token,
                });
            }
            match token.parse::<f64>() {
                Ok(value) if value.is_finite() => {
                    self.reals += 1;
                    Ok(())
                }
                _ => Err(StepError::InvalidNumber {
                    line,
                    column,
                    text: token,
                }),
            }
        } else {
            match token.parse::<i64>() {
                Ok(_) => Ok(()),
                Err(_) => Err(StepError::InvalidNumber {
                    line,
                    column,
                    text: token,
                }),
            }
        }
    }

    fn parse_entity_number(&mut self, line: usize, column: usize) -> Result<u32, StepError> {
        let mut digits = String::new();
        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() {
                digits.push(ch);
                self.bump();
            } else {
                break;
            }
        }
        match digits.parse::<u32>() {
            Ok(id) if id > 0 => Ok(id),
            _ => Err(StepError::InvalidEntityId {
                line,
                column,
                text: digits,
            }),
        }
    }

    fn expect_literal(&mut self, literal: &'static str) -> Result<(), StepError> {
        self.skip_ws();
        for expected in literal.chars() {
            match self.peek() {
                Some(ch) if ch == expected => {
                    self.bump();
                }
                _ => return Err(self.syntax(literal)),
            }
        }
        Ok(())
    }

    fn expect_punct(&mut self, expected: char, label: &'static str) -> Result<(), StepError> {
        self.skip_ws();
        match self.peek() {
            Some(ch) if ch == expected => {
                self.bump();
                Ok(())
            }
            _ => Err(self.syntax(label)),
        }
    }

    fn parse_keyword(&mut self) -> Result<String, StepError> {
        self.skip_ws();
        let Some(first) = self.peek().filter(char::is_ascii_uppercase) else {
            return Err(self.syntax("uppercase entity keyword"));
        };
        self.bump();
        let mut name = String::new();
        name.push(first);
        while let Some(ch) = self.peek() {
            if ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_' {
                name.push(ch);
                self.bump();
            } else {
                break;
            }
        }
        Ok(name)
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|ch| ch.is_ascii_whitespace()) {
            self.bump();
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.chars.peek().map(|&(_, ch)| ch)
    }

    fn bump(&mut self) -> Option<char> {
        let (_, ch) = self.chars.next()?;
        if ch == '\n' {
            self.line = self.line.saturating_add(1);
            self.column = 1;
        } else {
            self.column = self.column.saturating_add(1);
        }
        Some(ch)
    }

    fn syntax(&self, expected: &'static str) -> StepError {
        StepError::Syntax {
            line: self.line,
            column: self.column,
            expected,
        }
    }
}
