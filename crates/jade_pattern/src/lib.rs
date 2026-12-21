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
        }
    }
}

/// Writes a segment so that it reads as one term. Groups it when it is not one atom.
struct Atom<'a>(&'a Segment);

impl Display for Atom<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Segment::Single(_) | Segment::Wildcard | Segment::Bag(_) | Segment::Except(_) => {
                write!(f, "{}", self.0)
            }
            _ => write!(f, "({})", self.0),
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
            if self
                .peek()
                .is_none_or(|c| matches!(c, ';' | '\n' | ',' | ']' | ')'))
            {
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
                Some('!') => {
                    self.pos += 1;
                    Segment::All(Box::new(segment))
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
        ] {
            let pattern = Pattern::parse(src).expect("pattern parses");
            let again = Pattern::parse(&pattern.to_string()).expect("display parses");
            assert_eq!(again.expand(), pattern.expand(), "{src} changed");
        }
    }

    #[test]
    fn rejects_bad_input() {
        let too_long = "T".repeat(22);
        for src in ["X", "(T", "[]", "T]", too_long.as_str()] {
            assert!(Pattern::parse(src).is_err(), "{src} should not parse");
        }
    }
}
