//! Pattern language, expanded to queues. See `docs/pattern.md`.

use std::fmt::Display;

use itertools::Itertools;
use jade_core::piece::Piece;

mod condense;

pub use condense::condense;

/// The most pieces in one queue. Matches `jade_solve::Queue::CAP`.
pub const MAX_LEN: usize = 21;

/// A parsed pattern: top-level alternatives, separated by `;` or a newline.
#[derive(Clone, PartialEq, Debug)]
pub struct Pattern(Vec<Segment>);

#[derive(Clone, PartialEq, Debug)]
enum Segment {
    Single(Piece),
    /// Juxtaposed terms, the product of their expansions.
    Sequence(Vec<Self>),
    /// `[..]`: any one of the items.
    Bag(Vec<Self>),
    /// `[^..]`: any piece that no item uses.
    Except(Vec<Self>),
    Wildcard,
    /// `Ap<n>`: ordered selections of `n` queues from `A`.
    Permute(Box<Self>, usize),
    /// `Ac<n>`: unordered selections of `n` queues from `A`.
    Choose(Box<Self>, usize),
    /// `A!`: every ordering of the pieces of `A`.
    All(Box<Self>),
    /// `A{cond}`: the expansions of `A` that satisfy `cond`.
    Filter(Box<Self>, Condition),
}

/// A test on one queue. See `docs/pattern.md`.
#[derive(Clone, PartialEq, Debug)]
enum Condition {
    And(Vec<Self>),
    Or(Vec<Self>),
    Not(Box<Self>),
    /// `X<op>Y`: an occurrence of `X` and one of `Y` compare under `op`.
    Order(Box<Pattern>, Box<Pattern>, Comparator),
    /// `X<op>n`: the number of non-overlapping occurrences of `X` compares with `n`.
    Count(Box<Pattern>, usize, Comparator),
    /// `X?`: `X` occurs.
    Exists(Box<Pattern>),
    /// `X@<op>n`: an occurrence of `X` starts at an index that compares with `n`.
    Position(Box<Pattern>, usize, Comparator),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Comparator {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// A pattern that cannot be read.
#[derive(Debug, PartialEq, Eq)]
pub struct ParseError(String);

impl Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ParseError {}

impl Pattern {
    /// Reads a pattern. A queue of the pattern may not be longer than `MAX_LEN`.
    ///
    /// # Errors
    ///
    /// Fails on bad syntax, an unknown piece, or a queue longer than `MAX_LEN`.
    pub fn parse(src: &str) -> Result<Self, ParseError> {
        let mut parser = Parser {
            chars: src.chars().collect(),
            pos: 0,
        };
        let pattern = parser.parse_pattern()?;
        parser.skip_ws();
        if parser.pos != parser.chars.len() {
            return parser.error("unexpected character");
        }
        let longest = pattern.0.iter().map(Segment::max_len).max().unwrap_or(0);
        if longest > MAX_LEN {
            return Err(ParseError(format!(
                "pattern expands to a queue of {longest} pieces, a queue holds {MAX_LEN}"
            )));
        }
        Ok(pattern)
    }

    /// Every queue of the pattern, without duplicates. Shorter queues come first.
    #[must_use]
    pub fn expand(&self) -> Vec<Vec<Piece>> {
        let mut queues: Vec<Vec<Piece>> = self.0.iter().flat_map(Segment::expand).collect();
        queues.sort_unstable_by_key(|q| {
            (q.len(), q.iter().fold(0_u64, |acc, &p| acc << 3 | p as u64))
        });
        queues.dedup();
        queues
    }
}

impl Display for Pattern {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, segment) in self.0.iter().enumerate() {
            if i > 0 {
                write!(f, ";")?;
            }
            write!(f, "{segment}")?;
        }
        Ok(())
    }
}

impl Display for Segment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Single(piece) => write!(f, "{piece:?}"),
            Self::Wildcard => write!(f, "*"),
            Self::Sequence(terms) => terms.iter().try_for_each(|term| write!(f, "{term}")),
            Self::Bag(items) => write_items(f, "[", items, "]"),
            Self::Except(items) => write_items(f, "[^", items, "]"),
            Self::Permute(inner, n) => write!(f, "{}p{n}", Atom(inner)),
            Self::Choose(inner, n) => write!(f, "{}c{n}", Atom(inner)),
            Self::All(inner) => write!(f, "{}!", Atom(inner)),
            Self::Filter(inner, condition) => write!(f, "{}{{{condition}}}", Atom(inner)),
        }
    }
}

impl Display for Condition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::And(parts) => {
                for (i, part) in parts.iter().enumerate() {
                    if i > 0 {
                        write!(f, "&")?;
                    }
                    if matches!(part, Self::Or(_)) {
                        write!(f, "({part})")?;
                    } else {
                        write!(f, "{part}")?;
                    }
                }
                Ok(())
            }
            Self::Or(parts) => {
                let parts: Vec<String> = parts.iter().map(ToString::to_string).collect();
                write!(f, "{}", parts.join("|"))
            }
            Self::Not(condition) => match **condition {
                Self::And(_) | Self::Or(_) => write!(f, "!({condition})"),
                _ => write!(f, "!{condition}"),
            },
            Self::Order(a, b, comparator) => {
                write!(f, "{a}{}{b}", comparator_symbol(*comparator))
            }
            Self::Count(a, n, comparator) => {
                write!(f, "{a}{}{n}", comparator_symbol(*comparator))
            }
            Self::Exists(a) => write!(f, "{a}?"),
            Self::Position(a, n, comparator) => {
                write!(f, "{a}@{}{n}", comparator_symbol(*comparator))
            }
        }
    }
}

const fn comparator_symbol(comparator: Comparator) -> &'static str {
    match comparator {
        Comparator::Eq => "==",
        Comparator::Ne => "!=",
        Comparator::Lt => "<",
        Comparator::Le => "<=",
        Comparator::Gt => ">",
        Comparator::Ge => ">=",
    }
}

/// Writes a segment so that it reads as one term. Groups it when it is not one atom.
struct Atom<'a>(&'a Segment);

impl Display for Atom<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Postfix operators apply left to right, so only a sequence needs a group.
        match self.0 {
            Segment::Sequence(_) => write!(f, "({})", self.0),
            _ => write!(f, "{}", self.0),
        }
    }
}

fn write_items(
    f: &mut std::fmt::Formatter<'_>,
    open: &str,
    items: &[Segment],
    close: &str,
) -> std::fmt::Result {
    write!(f, "{open}")?;
    for item in items {
        write!(f, "{}", Atom(item))?;
    }
    write!(f, "{close}")
}

impl std::str::FromStr for Pattern {
    type Err = ParseError;

    fn from_str(src: &str) -> Result<Self, Self::Err> {
        Self::parse(src)
    }
}

impl Segment {
    fn expand(&self) -> Vec<Vec<Piece>> {
        match self {
            Self::Single(piece) => vec![vec![*piece]],
            Self::Wildcard => Piece::ALL.iter().map(|&p| vec![p]).collect(),
            Self::Sequence(terms) => terms.iter().fold(vec![Vec::new()], |prefixes, term| {
                let suffixes = term.expand();
                prefixes
                    .iter()
                    .flat_map(|prefix| {
                        suffixes
                            .iter()
                            .map(move |suffix| [prefix.as_slice(), suffix.as_slice()].concat())
                    })
                    .collect()
            }),
            Self::Bag(items) => items.iter().flat_map(Self::expand).collect(),
            Self::Except(items) => {
                let used: Vec<Piece> = items.iter().flat_map(Self::expand).flatten().collect();
                Piece::ALL
                    .into_iter()
                    .filter(|p| !used.contains(p))
                    .map(|p| vec![p])
                    .collect()
            }
            Self::Permute(inner, n) => inner
                .expand()
                .into_iter()
                .permutations(*n)
                .map(|perm| perm.concat())
                .collect(),
            Self::Choose(inner, n) => inner
                .expand()
                .into_iter()
                .combinations(*n)
                .map(|comb| comb.concat())
                .collect(),
            Self::All(inner) => {
                let pieces: Vec<Piece> = inner.expand().into_iter().flatten().collect();
                let len = pieces.len();
                pieces.into_iter().permutations(len).collect()
            }
            Self::Filter(inner, condition) => inner
                .expand()
                .into_iter()
                .filter(|queue| condition.evaluate(queue))
                .collect(),
        }
    }

    /// The most pieces that any expansion of this segment has.
    fn max_len(&self) -> usize {
        match self {
            Self::Single(_) | Self::Wildcard | Self::Except(_) => 1,
            Self::Sequence(terms) => terms
                .iter()
                .map(Self::max_len)
                .fold(0, usize::saturating_add),
            Self::Bag(items) => items.iter().map(Self::max_len).max().unwrap_or(0),
            Self::Permute(inner, n) | Self::Choose(inner, n) => largest_sum(inner, *n),
            Self::All(inner) => inner.expand().iter().map(Vec::len).sum(),
            Self::Filter(inner, _) => inner.max_len(),
        }
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn error<T>(&self, msg: &str) -> Result<T, ParseError> {
        Err(ParseError(format!("{msg} at character {}", self.pos)))
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_next(&self) -> Option<char> {
        self.chars.get(self.pos + 1).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        if found {
            self.pos += 1;
        }
        found
    }

    fn expect(&mut self, c: char) -> Result<(), ParseError> {
        if self.eat(c) {
            Ok(())
        } else {
            self.error(&format!("expected '{c}'"))
        }
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_whitespace() && c != '\n') {
            self.pos += 1;
        }
    }

    fn skip_all_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    fn digits(&mut self) -> Result<usize, ParseError> {
        let mut n: usize = 0;
        let mut seen = false;
        while let Some(d) = self.peek().and_then(|c| c.to_digit(10)) {
            n = n
                .checked_mul(10)
                .and_then(|v| v.checked_add(d as usize))
                .ok_or_else(|| ParseError(format!("number too large at character {}", self.pos)))?;
            seen = true;
            self.pos += 1;
        }
        if seen {
            Ok(n)
        } else {
            self.error("expected digits")
        }
    }

    fn parse_pattern(&mut self) -> Result<Pattern, ParseError> {
        self.skip_all_ws();
        let mut segments = vec![self.parse_sequence()?];
        loop {
            self.skip_ws();
            if self.eat(';') || self.eat('\n') {
                self.skip_all_ws();
                if self.peek().is_none() {
                    break;
                }
                segments.push(self.parse_sequence()?);
            } else {
                break;
            }
        }
        Ok(Pattern(segments))
    }

    /// Terms separated by `,`.
    fn parse_sequence(&mut self) -> Result<Segment, ParseError> {
        let mut terms = vec![self.parse_concatenation()?];
        self.skip_ws();
        while self.eat(',') {
            terms.push(self.parse_concatenation()?);
            self.skip_ws();
        }
        Ok(one_or_sequence(terms))
    }

    /// Terms side by side, as a product. Stops at a token that cannot start a term.
    fn parse_concatenation(&mut self) -> Result<Segment, ParseError> {
        let mut terms = vec![self.parse_term()?];
        loop {
            self.skip_ws();
            if self.peek().is_none_or(|c| {
                matches!(
                    c,
                    ';' | '\n'
                        | ','
                        | ']'
                        | ')'
                        | '}'
                        | '&'
                        | '|'
                        | '<'
                        | '>'
                        | '='
                        | '!'
                        | '?'
                        | '@'
                )
            }) {
                break;
            }
            terms.push(self.parse_term()?);
        }
        Ok(one_or_sequence(terms))
    }

    fn parse_term(&mut self) -> Result<Segment, ParseError> {
        self.skip_ws();
        let mut segment = self.parse_atom()?;
        loop {
            self.skip_ws();
            segment = match self.peek() {
                Some('p') => {
                    self.pos += 1;
                    Segment::Permute(Box::new(segment), self.digits()?)
                }
                Some('c') => {
                    self.pos += 1;
                    Segment::Choose(Box::new(segment), self.digits()?)
                }
                // `!=` starts a comparison inside a condition, not the `All` postfix.
                Some('!') if self.peek_next() != Some('=') => {
                    self.pos += 1;
                    Segment::All(Box::new(segment))
                }
                Some('{') => {
                    self.pos += 1;
                    let condition = self.parse_condition()?;
                    self.skip_ws();
                    self.expect('}')?;
                    Segment::Filter(Box::new(segment), condition)
                }
                _ => return Ok(segment),
            };
        }
    }

    fn parse_atom(&mut self) -> Result<Segment, ParseError> {
        match self.peek() {
            Some('*') => {
                self.pos += 1;
                Ok(Segment::Wildcard)
            }
            Some('(') => {
                self.pos += 1;
                let inner = self.parse_sequence()?;
                self.skip_ws();
                self.expect(')')?;
                Ok(inner)
            }
            Some('[') => self.parse_bag(),
            Some(c) if c.is_alphabetic() => {
                let piece = Piece::try_from(c).map_err(|c| {
                    ParseError(format!("unknown piece '{c}' at character {}", self.pos))
                })?;
                self.pos += 1;
                Ok(Segment::Single(piece))
            }
            Some(c) => self.error(&format!("expected a piece, found '{c}'")),
            None => self.error("unexpected end of input"),
        }
    }

    /// `|` joins `and` terms. It binds the least.
    fn parse_condition(&mut self) -> Result<Condition, ParseError> {
        let mut parts = vec![self.parse_and_term()?];
        loop {
            self.skip_ws();
            if !self.eat('|') {
                break;
            }
            parts.push(self.parse_and_term()?);
        }
        Ok(if parts.len() == 1 {
            parts.swap_remove(0)
        } else {
            Condition::Or(parts)
        })
    }

    fn parse_and_term(&mut self) -> Result<Condition, ParseError> {
        let mut parts = vec![self.parse_unary()?];
        loop {
            self.skip_ws();
            if !self.eat('&') {
                break;
            }
            parts.push(self.parse_unary()?);
        }
        Ok(if parts.len() == 1 {
            parts.swap_remove(0)
        } else {
            Condition::And(parts)
        })
    }

    fn parse_unary(&mut self) -> Result<Condition, ParseError> {
        self.skip_ws();
        if self.eat('!') {
            return Ok(Condition::Not(Box::new(self.parse_unary()?)));
        }
        if self.eat('(') {
            let inner = self.parse_condition()?;
            self.skip_ws();
            self.expect(')')?;
            return Ok(inner);
        }
        self.parse_comparison()
    }

    fn parse_comparison(&mut self) -> Result<Condition, ParseError> {
        let lhs = Box::new(Pattern(vec![self.parse_concatenation()?]));
        self.skip_ws();
        if self.eat('?') {
            return Ok(Condition::Exists(lhs));
        }
        if self.eat('@') {
            let comparator = self.parse_relop()?;
            self.skip_ws();
            let n = self.digits()?;
            return Ok(Condition::Position(lhs, n, comparator));
        }
        let comparator = self.parse_relop()?;
        self.skip_ws();
        if self.peek().is_some_and(|c| c.is_ascii_digit()) {
            let n = self.digits()?;
            return Ok(Condition::Count(lhs, n, comparator));
        }
        let rhs = Box::new(Pattern(vec![self.parse_concatenation()?]));
        Ok(Condition::Order(lhs, rhs, comparator))
    }

    fn parse_relop(&mut self) -> Result<Comparator, ParseError> {
        self.skip_ws();
        let (comparator, len) = match (self.peek(), self.peek_next()) {
            (Some('='), Some('=')) => (Comparator::Eq, 2),
            (Some('!'), Some('=')) => (Comparator::Ne, 2),
            (Some('<'), Some('=')) => (Comparator::Le, 2),
            (Some('>'), Some('=')) => (Comparator::Ge, 2),
            (Some('<'), _) => (Comparator::Lt, 1),
            (Some('>'), _) => (Comparator::Gt, 1),
            _ => return self.error("expected a comparison operator"),
        };
        self.pos += len;
        Ok(comparator)
    }

    fn parse_bag(&mut self) -> Result<Segment, ParseError> {
        self.expect('[')?;
        let except = self.eat('^');
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(']') {
                break;
            }
            items.push(self.parse_term()?);
        }
        self.expect(']')?;
        if items.is_empty() {
            return self.error("empty bag");
        }
        Ok(if except {
            Segment::Except(items)
        } else {
            Segment::Bag(items)
        })
    }
}

impl Condition {
    fn evaluate(&self, pieces: &[Piece]) -> bool {
        match self {
            Self::And(parts) => parts.iter().all(|c| c.evaluate(pieces)),
            Self::Or(parts) => parts.iter().any(|c| c.evaluate(pieces)),
            Self::Not(condition) => !condition.evaluate(pieces),
            Self::Order(a, b, comparator) => {
                let aw = occurrences(a, pieces);
                let bw = occurrences(b, pieces);
                if aw.is_empty() || bw.is_empty() {
                    return false;
                }
                match comparator {
                    Comparator::Eq => aw.iter().any(|wa| bw.contains(wa)),
                    Comparator::Ne => !aw.iter().any(|wa| bw.contains(wa)),
                    Comparator::Lt | Comparator::Le => {
                        aw.iter().any(|wa| bw.iter().any(|wb| wa.1 <= wb.0))
                    }
                    Comparator::Gt | Comparator::Ge => {
                        bw.iter().any(|wb| aw.iter().any(|wa| wb.1 <= wa.0))
                    }
                }
            }
            Self::Count(a, n, comparator) => compare(count_occurrences(a, pieces), *n, *comparator),
            Self::Exists(a) => count_occurrences(a, pieces) > 0,
            Self::Position(a, n, comparator) => occurrences(a, pieces)
                .iter()
                .any(|(start, _)| compare(*start, *n, *comparator)),
        }
    }
}

fn compare(value: usize, n: usize, comparator: Comparator) -> bool {
    match comparator {
        Comparator::Eq => value == n,
        Comparator::Ne => value != n,
        Comparator::Lt => value < n,
        Comparator::Le => value <= n,
        Comparator::Gt => value > n,
        Comparator::Ge => value >= n,
    }
}

/// The end index of the longest expansion of `pattern` that matches at `start`, if any.
fn longest_match_end(pattern: &Pattern, pieces: &[Piece], start: usize) -> Option<usize> {
    pattern
        .expand()
        .iter()
        .filter(|expansion| {
            !expansion.is_empty()
                && start + expansion.len() <= pieces.len()
                && pieces[start..start + expansion.len()] == expansion[..]
        })
        .map(|expansion| start + expansion.len())
        .max()
}

/// Every `(start, end)` window of `pieces` matched by some expansion of `pattern`.
fn occurrences(pattern: &Pattern, pieces: &[Piece]) -> Vec<(usize, usize)> {
    let mut result = Vec::new();
    for expansion in pattern.expand() {
        let len = expansion.len();
        if len == 0 || len > pieces.len() {
            continue;
        }
        for start in 0..=(pieces.len() - len) {
            if pieces[start..start + len] == expansion[..] {
                result.push((start, start + len));
            }
        }
    }
    result.sort_unstable();
    result.dedup();
    result
}

/// The number of non-overlapping matches of `pattern`, counted left to right.
/// At each position the longest match is taken.
fn count_occurrences(pattern: &Pattern, pieces: &[Piece]) -> usize {
    let mut count = 0;
    let mut pos = 0;
    while pos < pieces.len() {
        match longest_match_end(pattern, pieces, pos) {
            Some(end) => {
                count += 1;
                pos = end;
            }
            None => pos += 1,
        }
    }
    count
}

/// The sum of the `n` longest expansions of `segment`. A `Permute` or `Choose` joins `n` of them.
fn largest_sum(segment: &Segment, n: usize) -> usize {
    segment
        .expand()
        .iter()
        .map(Vec::len)
        .sorted_unstable_by(|a, b| b.cmp(a))
        .take(n)
        .sum()
}

fn one_or_sequence(mut terms: Vec<Segment>) -> Segment {
    if terms.len() == 1 {
        terms.swap_remove(0)
    } else {
        Segment::Sequence(terms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expand(src: &str) -> Vec<Vec<Piece>> {
        Pattern::parse(src).expect("pattern parses").expand()
    }

    #[test]
    fn single_piece_and_sequence() {
        let set = expand("TI");
        assert_eq!(set, [vec![Piece::T, Piece::I]]);
    }

    #[test]
    fn bag_takes_one_item() {
        assert_eq!(expand("[TI]").len(), 2);
        assert_eq!(expand("[TI],[JL]").len(), 4);
    }

    #[test]
    fn except_takes_the_rest() {
        assert_eq!(expand("[^TI]").len(), 5);
    }

    #[test]
    fn wildcard_permute_is_t_p4() {
        assert_eq!(expand("*p4").len(), 840);
        assert_eq!(expand("T*p4").len(), 840);
        assert!(
            expand("T*p4")
                .iter()
                .all(|q| q.len() == 5 && q[0] == Piece::T)
        );
    }

    #[test]
    fn all_orders_a_bag() {
        assert_eq!(expand("[JLO]!").len(), 6);
    }

    #[test]
    fn choose_is_unordered() {
        assert_eq!(expand("*c2").len(), 21);
    }

    #[test]
    fn top_level_segments_are_alternatives() {
        assert_eq!(expand("T;I").len(), 2);
        assert_eq!(expand("T\nI").len(), 2);
    }

    #[test]
    fn group_and_comma_match_juxtaposition() {
        assert_eq!(expand("(TI)J"), expand("TIJ"));
        assert_eq!(expand("T,I"), expand("TI"));
    }

    #[test]
    fn display_parses_to_the_same_set() {
        for src in [
            "TI",
            "[TI],[JL]",
            "[^TI]",
            "*c2",
            "T;I",
            "(TI)[JL]",
            "[JLO]!*p4",
            "*p2{T?&I?}",
            "*p2{!(T?|I?)}",
            "*p3{T<I}",
            "*p3{T!=I}",
            "*p2{T@<=1}",
            "*p2{T==1}",
        ] {
            let pattern = Pattern::parse(src).expect("pattern parses");
            let again = Pattern::parse(&pattern.to_string()).expect("display parses");
            assert_eq!(again.expand(), pattern.expand(), "{src} changed");
        }
    }

    #[test]
    fn filters_count_queues() {
        assert_eq!(expand("*p2{T?}").len(), 12);
        assert_eq!(expand("*p2{T?&I?}").len(), 2);
        assert_eq!(expand("*p2{!T?}").len(), 30);
        assert_eq!(expand("*p2{T@==0}").len(), 6);
        assert_eq!(expand("*p2{T==1}").len(), 12);
        assert_eq!(expand("*p3{T<I}").len(), 15);
        assert_eq!(expand("*p3{T!=I}").len(), 30);
    }

    #[test]
    fn rejects_bad_input() {
        let too_long = "T".repeat(22);
        for src in ["X", "(T", "[]", "T]", too_long.as_str()] {
            assert!(Pattern::parse(src).is_err(), "{src} should not parse");
        }
    }
}
