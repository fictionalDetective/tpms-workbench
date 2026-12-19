// SPDX-License-Identifier: Apache-2.0

//! Formula parser with byte spans and readable errors.
//!
//! The grammar is guide §18.3:
//!
//! ```text
//! expr   = term { ('+' | '-') term }
//! term   = unary { ('*' | '/') unary }
//! unary  = '-' unary | power
//! power  = atom [ '^' unary ]
//! atom   = number | ident | ident '(' [ expr { ',' expr } ] ')' | '(' expr ')'
//! ```
//!
//! Lower-case `x`, `y` and `z` are phase variables. `sin`, `cos`, `exp`, `abs`
//! (one argument) and `min`, `max` (two arguments) are the built-in functions;
//! every other identifier is a named parameter, bound to a [`ParamId`] in
//! first-occurrence order. Multiplication must be explicit (D-005). Integer
//! powers use an optionally signed, optionally parenthesised integer literal
//! exponent, and `/` is desugared as multiplication by the right operand to the
//! power `-1` because the arena has no division node.

use std::fmt;

use crate::arena::{Arena, Axis, ExprId, ParamId};

/// A half-open byte range `[start, end)` into the formula source.
///
/// `start` and `end` are UTF-8 byte offsets; `end` is exclusive. The range can be
/// empty (for example at end of input), in which case `start == end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Span {
    start: usize,
    end: usize,
}

impl Span {
    /// Creates a span from byte offsets `start` and `end`.
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// Returns the inclusive start byte offset.
    pub const fn start(self) -> usize {
        self.start
    }

    /// Returns the exclusive end byte offset.
    pub const fn end(self) -> usize {
        self.end
    }

    /// Returns the span length in bytes, saturating at zero if `end < start`.
    pub const fn len(self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Returns `true` when the span has zero length.
    pub const fn is_empty(self) -> bool {
        self.start >= self.end
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}..{}", self.start, self.end)
    }
}

/// A readable formula parse error together with its source span.
///
/// `line` and `column` are one-based; `column` counts characters since the last
/// `\n`. The byte span supports underlining the offending text directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    span: Span,
    line: usize,
    column: usize,
    message: String,
}

impl ParseError {
    fn new(src: &str, span: Span, message: impl Into<String>) -> Self {
        let (line, column) = line_column(src, span.start());
        Self {
            span,
            line,
            column,
            message: message.into(),
        }
    }

    /// Returns the byte range in the source that caused the error.
    pub const fn span(&self) -> Span {
        self.span
    }

    /// Returns the one-based source line of the error start.
    pub const fn line(&self) -> usize {
        self.line
    }

    /// Returns the one-based source column of the error start.
    pub const fn column(&self) -> usize {
        self.column
    }

    /// Returns the short error message without the line and column prefix.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.column, self.message
        )
    }
}

impl std::error::Error for ParseError {}

/// Converts a byte offset to one-based line and character-column numbers.
fn line_column(src: &str, offset: usize) -> (usize, usize) {
    let mut line = 1_usize;
    let mut column = 1_usize;
    for (index, ch) in src.char_indices() {
        if index >= offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

/// A parsed formula: the arena root plus the named-parameter table.
///
/// `parameters()[id.index()]` is the source name of [`ParamId`]. The table is
/// owned by the parse result, not the arena, and parameter ids are assigned in
/// first-occurrence order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedExpression {
    root: ExprId,
    parameters: Vec<String>,
}

impl ParsedExpression {
    /// Returns the arena node id of the parsed expression root.
    pub const fn root(&self) -> ExprId {
        self.root
    }

    /// Returns parameter names indexed by `ParamId::index()`.
    pub fn parameters(&self) -> &[String] {
        &self.parameters
    }

    /// Returns the id bound to `name`, or `None` if the formula never uses it.
    pub fn parameter_id(&self, name: &str) -> Option<ParamId> {
        let index = self.parameters.iter().position(|entry| entry == name)?;
        let index = u32::try_from(index).ok()?;
        Some(ParamId::new(index))
    }

    /// Returns the source name bound to `id`, or `None` if it is out of range.
    pub fn parameter_name(&self, id: ParamId) -> Option<&str> {
        self.parameters.get(id.index()).map(String::as_str)
    }
}

/// Parses `src` into `arena` and returns the root plus its parameter table.
///
/// The same source parsed twice into the same arena returns the same root id and
/// adds no nodes. Each call creates a fresh parameter table, so callers normally
/// keep one parse result per arena (or reparse the same source); ids are
/// arena-local.
pub fn parse(arena: &mut Arena, src: &str) -> Result<ParsedExpression, ParseError> {
    let tokens = tokenize(src)?;
    let mut parser = Parser {
        src,
        arena,
        tokens,
        pos: 0,
        prev_end: 0,
        depth: 0,
        parameters: Vec::new(),
    };
    let root = parser.parse_expr()?;
    let leftover = parser.peek();
    if leftover.kind != TokenKind::Eof {
        let description = parser.describe(leftover);
        let message = if is_atom_start(leftover.kind) {
            format!(
                "unexpected {description}; implicit multiplication is not supported, insert `*`"
            )
        } else {
            format!("unexpected {description} after expression")
        };
        return Err(parser.error(leftover.span, message));
    }
    Ok(ParsedExpression {
        root,
        parameters: parser.parameters,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum TokenKind {
    Number(f64),
    Ident,
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    LParen,
    RParen,
    Comma,
    Eof,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Token {
    kind: TokenKind,
    span: Span,
}

fn is_atom_start(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Number(_) | TokenKind::Ident | TokenKind::LParen
    )
}

fn punct_kind(ch: char) -> Option<TokenKind> {
    match ch {
        '+' => Some(TokenKind::Plus),
        '-' => Some(TokenKind::Minus),
        '*' => Some(TokenKind::Star),
        '/' => Some(TokenKind::Slash),
        '^' => Some(TokenKind::Caret),
        '(' => Some(TokenKind::LParen),
        ')' => Some(TokenKind::RParen),
        ',' => Some(TokenKind::Comma),
        _ => None,
    }
}

struct Cursor<'a> {
    src: &'a str,
    offset: usize,
}

impl<'a> Cursor<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, offset: 0 }
    }

    fn offset(&self) -> usize {
        self.offset
    }

    fn peek(&self) -> Option<char> {
        self.src
            .get(self.offset..)
            .and_then(|rest| rest.chars().next())
    }

    fn peek_second(&self) -> Option<char> {
        self.src.get(self.offset..).and_then(|rest| {
            let mut chars = rest.chars();
            chars.next();
            chars.next()
        })
    }

    fn bump(&mut self) -> Option<(usize, char)> {
        let ch = self.peek()?;
        let start = self.offset;
        self.offset += ch.len_utf8();
        Some((start, ch))
    }

    fn bump_if(&mut self, predicate: impl Fn(char) -> bool) -> bool {
        if self.peek().is_some_and(&predicate) {
            self.bump();
            true
        } else {
            false
        }
    }
}

fn tokenize(src: &str) -> Result<Vec<Token>, ParseError> {
    let mut cursor = Cursor::new(src);
    let mut tokens = Vec::new();
    while let Some(ch) = cursor.peek() {
        if ch.is_whitespace() {
            cursor.bump();
            continue;
        }
        let start = cursor.offset();
        if let Some(kind) = punct_kind(ch) {
            cursor.bump();
            tokens.push(Token {
                kind,
                span: Span::new(start, cursor.offset()),
            });
            continue;
        }
        if ch.is_ascii_digit()
            || (ch == '.'
                && cursor
                    .peek_second()
                    .is_some_and(|next| next.is_ascii_digit()))
        {
            tokens.push(lex_number(src, &mut cursor)?);
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '_' {
            cursor.bump();
            while cursor.bump_if(|next| next.is_ascii_alphanumeric() || next == '_') {}
            tokens.push(Token {
                kind: TokenKind::Ident,
                span: Span::new(start, cursor.offset()),
            });
            continue;
        }
        let end = start + ch.len_utf8();
        return Err(ParseError::new(
            src,
            Span::new(start, end),
            format!("unexpected character `{ch}`"),
        ));
    }
    let end = src.len();
    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span::new(end, end),
    });
    Ok(tokens)
}

fn lex_number(src: &str, cursor: &mut Cursor<'_>) -> Result<Token, ParseError> {
    let start = cursor.offset();
    while cursor.bump_if(|ch| ch.is_ascii_digit()) {}
    if cursor.peek() == Some('.') {
        cursor.bump();
        let before = cursor.offset();
        while cursor.bump_if(|ch| ch.is_ascii_digit()) {}
        if cursor.offset() == before {
            let span = Span::new(start, cursor.offset());
            return Err(ParseError::new(
                src,
                span,
                "invalid number: expected digits after `.`",
            ));
        }
    }
    if matches!(cursor.peek(), Some('e' | 'E')) {
        cursor.bump();
        if matches!(cursor.peek(), Some('+' | '-')) {
            cursor.bump();
        }
        let before = cursor.offset();
        while cursor.bump_if(|ch| ch.is_ascii_digit()) {}
        if cursor.offset() == before {
            let span = Span::new(start, cursor.offset());
            return Err(ParseError::new(
                src,
                span,
                "invalid number: missing digits in exponent",
            ));
        }
    }
    let span = Span::new(start, cursor.offset());
    let raw = src.get(span.start()..span.end()).unwrap_or("");
    let value = raw
        .parse::<f64>()
        .map_err(|_| ParseError::new(src, span, format!("invalid number `{raw}`")))?;
    if !value.is_finite() {
        return Err(ParseError::new(
            src,
            span,
            format!("number `{raw}` is out of range for f64"),
        ));
    }
    Ok(Token {
        kind: TokenKind::Number(value),
        span,
    })
}

const MAX_NESTING: usize = 256;

struct Parser<'a, 'b> {
    src: &'a str,
    arena: &'b mut Arena,
    tokens: Vec<Token>,
    pos: usize,
    prev_end: usize,
    depth: usize,
    parameters: Vec<String>,
}

impl Parser<'_, '_> {
    fn enter_nesting(&mut self) -> Result<(), ParseError> {
        if self.depth >= MAX_NESTING {
            return Err(self.error(
                self.peek().span,
                format!("formula is nested too deeply (limit {MAX_NESTING})"),
            ));
        }
        self.depth += 1;
        Ok(())
    }

    fn leave_nesting(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn peek(&self) -> Token {
        self.tokens.get(self.pos).copied().unwrap_or(Token {
            kind: TokenKind::Eof,
            span: Span::new(self.src.len(), self.src.len()),
        })
    }

    fn advance(&mut self) -> Token {
        let token = self.peek();
        if token.kind != TokenKind::Eof {
            self.pos += 1;
            self.prev_end = token.span.end();
        }
        token
    }

    fn text(&self, span: Span) -> &str {
        self.src.get(span.start()..span.end()).unwrap_or("")
    }

    fn error(&self, span: Span, message: impl Into<String>) -> ParseError {
        ParseError::new(self.src, span, message)
    }

    fn describe(&self, token: Token) -> String {
        match token.kind {
            TokenKind::Eof => String::from("end of input"),
            TokenKind::Number(_) => format!("number `{}`", self.text(token.span)),
            TokenKind::Ident => format!("`{}`", self.text(token.span)),
            TokenKind::Plus => String::from("`+`"),
            TokenKind::Minus => String::from("`-`"),
            TokenKind::Star => String::from("`*`"),
            TokenKind::Slash => String::from("`/`"),
            TokenKind::Caret => String::from("`^`"),
            TokenKind::LParen => String::from("`(`"),
            TokenKind::RParen => String::from("`)`"),
            TokenKind::Comma => String::from("`,`"),
        }
    }

    fn consume_punct(&mut self, kind: TokenKind) -> Option<Span> {
        let token = self.peek();
        if token.kind == kind {
            self.advance();
            Some(token.span)
        } else {
            None
        }
    }

    fn expect_punct(&mut self, kind: TokenKind, expected: &str) -> Result<Span, ParseError> {
        if let Some(span) = self.consume_punct(kind) {
            return Ok(span);
        }
        let found = self.peek();
        let description = self.describe(found);
        let hint = if kind == TokenKind::RParen && is_atom_start(found.kind) {
            "; implicit multiplication is not supported, insert `*`"
        } else {
            ""
        };
        Err(self.error(
            found.span,
            format!("expected {expected}, found {description}{hint}"),
        ))
    }

    fn parse_expr(&mut self) -> Result<ExprId, ParseError> {
        let mut lhs = self.parse_term()?;
        loop {
            let op = self.peek();
            match op.kind {
                TokenKind::Plus => {
                    self.advance();
                    let rhs = self.parse_term()?;
                    lhs = self.arena.add(lhs, rhs);
                }
                TokenKind::Minus => {
                    self.advance();
                    let rhs = self.parse_term()?;
                    let negated = self.arena.neg(rhs);
                    lhs = self.arena.add(lhs, negated);
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_term(&mut self) -> Result<ExprId, ParseError> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = self.peek();
            match op.kind {
                TokenKind::Star => {
                    self.advance();
                    let rhs = self.parse_unary()?;
                    lhs = self.arena.mul(lhs, rhs);
                }
                TokenKind::Slash => {
                    self.advance();
                    let rhs = self.parse_unary()?;
                    let reciprocal = self.arena.powi(rhs, -1);
                    lhs = self.arena.mul(lhs, reciprocal);
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<ExprId, ParseError> {
        self.enter_nesting()?;
        let result = self.parse_unary_inner();
        self.leave_nesting();
        result
    }

    fn parse_unary_inner(&mut self) -> Result<ExprId, ParseError> {
        if self.consume_punct(TokenKind::Minus).is_some() {
            let inner = self.parse_unary()?;
            return Ok(self.arena.neg(inner));
        }
        self.parse_power()
    }

    fn parse_power(&mut self) -> Result<ExprId, ParseError> {
        let base = self.parse_atom()?;
        if self.consume_punct(TokenKind::Caret).is_none() {
            return Ok(base);
        }
        let exponent = self.parse_integer_exponent()?;
        Ok(self.arena.powi(base, exponent))
    }

    fn parse_atom(&mut self) -> Result<ExprId, ParseError> {
        let token = self.peek();
        match token.kind {
            TokenKind::Number(value) => {
                self.advance();
                Ok(self.arena.constant(value))
            }
            TokenKind::Ident => {
                self.advance();
                let name = self.text(token.span).to_owned();
                if self.peek().kind == TokenKind::LParen {
                    self.parse_call(&name, token.span)
                } else {
                    self.resolve_identifier(&name, token.span)
                }
            }
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expr()?;
                self.expect_punct(TokenKind::RParen, "`)`")?;
                Ok(inner)
            }
            _ => {
                let description = self.describe(token);
                Err(self.error(
                    token.span,
                    format!("expected expression, found {description}"),
                ))
            }
        }
    }

    fn resolve_identifier(&mut self, name: &str, span: Span) -> Result<ExprId, ParseError> {
        let axis = match name {
            "x" => Some(Axis::X),
            "y" => Some(Axis::Y),
            "z" => Some(Axis::Z),
            _ => None,
        };
        if let Some(axis) = axis {
            return Ok(self.arena.var(axis));
        }
        if function_arity(name).is_some() {
            return Err(self.error(span, format!("function `{name}` must be followed by `(`")));
        }
        let id = self.intern_parameter(name, span)?;
        Ok(self.arena.param(id))
    }

    fn intern_parameter(&mut self, name: &str, span: Span) -> Result<ParamId, ParseError> {
        if let Some(index) = self.parameters.iter().position(|entry| entry == name) {
            let Ok(index) = u32::try_from(index) else {
                return Err(self.error(span, "too many named parameters"));
            };
            return Ok(ParamId::new(index));
        }
        let Ok(index) = u32::try_from(self.parameters.len()) else {
            return Err(self.error(span, "too many named parameters"));
        };
        self.parameters.push(name.to_owned());
        Ok(ParamId::new(index))
    }

    fn parse_call(&mut self, name: &str, ident_span: Span) -> Result<ExprId, ParseError> {
        if matches!(name, "x" | "y" | "z") {
            return Err(self.error(
                ident_span,
                format!("`{name}` is a variable, not a function; use `*` for multiplication"),
            ));
        }
        let Some(arity) = function_arity(name) else {
            return Err(self.error(
                ident_span,
                format!("unknown function `{name}`; use `*` for multiplication"),
            ));
        };
        self.advance();
        let mut args: Vec<ExprId> = Vec::new();
        if self.peek().kind != TokenKind::RParen {
            loop {
                args.push(self.parse_expr()?);
                if self.consume_punct(TokenKind::Comma).is_none() {
                    break;
                }
            }
        }
        let close = self.expect_punct(TokenKind::RParen, "`)`")?;
        let call_span = Span::new(ident_span.start(), close.end());
        if args.len() != arity {
            let plural = if arity == 1 { "argument" } else { "arguments" };
            return Err(self.error(
                call_span,
                format!(
                    "function `{name}` expects {arity} {plural}, found {}",
                    args.len()
                ),
            ));
        }
        self.build_call(name, &args, call_span)
    }

    fn build_call(
        &mut self,
        name: &str,
        args: &[ExprId],
        call_span: Span,
    ) -> Result<ExprId, ParseError> {
        match (name, args) {
            ("sin", [arg]) => Ok(self.arena.sin(*arg)),
            ("cos", [arg]) => Ok(self.arena.cos(*arg)),
            ("exp", [arg]) => Ok(self.arena.exp(*arg)),
            ("abs", [arg]) => Ok(self.arena.abs(*arg)),
            ("min", [lhs, rhs]) => Ok(self.arena.min(*lhs, *rhs)),
            ("max", [lhs, rhs]) => Ok(self.arena.max(*lhs, *rhs)),
            _ => Err(self.error(call_span, format!("unsupported function `{name}`"))),
        }
    }

    fn parse_integer_exponent(&mut self) -> Result<i32, ParseError> {
        let start = self.peek().span.start();
        let value = self.parse_exponent_value()?;
        let span = Span::new(start, self.prev_end.max(start));
        i32::try_from(value)
            .map_err(|_| self.error(span, format!("power exponent {value} does not fit in i32")))
    }

    fn parse_exponent_value(&mut self) -> Result<i64, ParseError> {
        self.enter_nesting()?;
        let result = self.parse_exponent_value_inner();
        self.leave_nesting();
        result
    }

    fn parse_exponent_value_inner(&mut self) -> Result<i64, ParseError> {
        let token = self.peek();
        if token.kind == TokenKind::Minus {
            self.advance();
            let inner = self.parse_exponent_value()?;
            let end = self.prev_end.max(token.span.end());
            return inner.checked_neg().ok_or_else(|| {
                self.error(
                    Span::new(token.span.start(), end),
                    "power exponent is out of range",
                )
            });
        }
        let base = self.parse_exponent_atom()?;
        if self.consume_punct(TokenKind::Caret).is_none() {
            return Ok(base);
        }
        let exp = self.parse_exponent_value()?;
        let span = Span::new(token.span.start(), self.prev_end.max(token.span.end()));
        let Ok(exp) = u32::try_from(exp) else {
            return Err(self.error(
                span,
                "power inside an exponent must have a non-negative exponent",
            ));
        };
        base.checked_pow(exp)
            .ok_or_else(|| self.error(span, "power exponent does not fit in i32"))
    }

    fn parse_exponent_atom(&mut self) -> Result<i64, ParseError> {
        let token = self.peek();
        match token.kind {
            TokenKind::Number(_) => {
                let raw = self.text(token.span);
                if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
                    return Err(self.error(
                        token.span,
                        format!("power exponent must be an integer literal, found `{raw}`"),
                    ));
                }
                let value = raw.parse::<i32>().map_err(|_| {
                    self.error(
                        token.span,
                        format!("power exponent `{raw}` does not fit in i32"),
                    )
                })?;
                self.advance();
                Ok(i64::from(value))
            }
            TokenKind::LParen => {
                self.advance();
                let value = self.parse_exponent_value()?;
                self.expect_punct(TokenKind::RParen, "`)` in power exponent")?;
                Ok(value)
            }
            _ => {
                let description = self.describe(token);
                Err(self.error(
                    token.span,
                    format!("power exponent must be an integer literal, found {description}"),
                ))
            }
        }
    }
}

fn function_arity(name: &str) -> Option<usize> {
    match name {
        "sin" | "cos" | "exp" | "abs" => Some(1),
        "min" | "max" => Some(2),
        _ => None,
    }
}
