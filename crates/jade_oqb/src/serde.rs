//! Serialization.

use std::io::Write;
use std::io::{self};

use jade_solve::fumen::encode_placements;
use jade_solve::fumen::unglue;

use crate::Decision;
use crate::decision::DecisionKind;

fn fumen_field(b: jade_core::board::Board, m: &[jade_core::placement::Move]) -> String {
    let glued = encode_placements(&b, m);
    let unglued = unglue(&glued).expect("encoded placements can be unglued");
    format!("{unglued}|{glued}")
}

impl Decision {
    /// Writes the decision tree in a simple indented format.
    ///
    /// The fumen field holds the unglued view and the original placement
    /// fumen, separated by `|`.
    pub fn write_indented<W: Write>(
        &self,
        output: &mut W,
        indent: usize,
        field: jade_core::board::Board,
    ) -> io::Result<()> {
        let pad = "\t".repeat(indent);
        match &self.kind {
            DecisionKind::Branch {
                field: next,
                mv,
                children,
                ..
            } => {
                writeln!(
                    output,
                    "{}{}\t{}\t{}",
                    pad,
                    fumen_field(field, &[*mv]),
                    self.leaves(),
                    self.cost
                )?;
                for (index, child) in children.iter().enumerate() {
                    let Some(child) = child else {
                        continue;
                    };
                    if let Some(reveal) = jade_core::piece::Piece::from_u8(index as u8) {
                        writeln!(output, "{pad}{reveal}")?;
                    }
                    child.write_indented(output, indent + 1, *next)?;
                }
            }
            DecisionKind::Partial {
                field: _,
                queue: _,
                hold: _,
                b2b: _,
                combo: _,
                steps,
                events,
            } => {
                let events = events
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(
                    output,
                    "{}{}\t{}\t{}\t{}\tpartial",
                    pad,
                    fumen_field(field, steps.as_slice()),
                    self.leaves(),
                    self.cost,
                    events
                )?;
            }
            DecisionKind::Solve {
                field: _,
                queue: _,
                hold: _,
                b2b: _,
                combo: _,
                steps,
                events,
            } => {
                let events = events
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(
                    output,
                    "{}{}\t{}\t{}\t{}",
                    pad,
                    fumen_field(field, steps.as_slice()),
                    self.leaves(),
                    self.cost,
                    events
                )?;
            }
            DecisionKind::Capped => {
                writeln!(output, "{}\t{}\t{}", pad, self.leaves(), self.cost)?;
            }
        }
        Ok(())
    }

    /// Returns the indented format as a string.
    #[must_use]
    pub fn to_indented_string(&self, field: jade_core::board::Board) -> String {
        let mut output = Vec::new();
        self.write_indented(&mut output, 0, field)
            .expect("writing to Vec cannot fail");
        String::from_utf8(output).expect("indented output is valid UTF-8")
    }
}
