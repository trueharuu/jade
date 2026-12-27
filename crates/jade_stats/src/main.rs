//! Summarises a pattern from a dump of OQB rows, without running the search.
//!
//! Usage: `jade_stats <PATTERN> <DUMP.tsv>`. Each queue of the pattern must have a row in the
//! dump, in the `jade_sheet` format. Prints one row: queue count, mean root score, PC leaf count,
//! unique leaf count and one joined fumen.

use std::collections::HashMap;
use std::collections::HashSet;
use std::error::Error;
use std::io::BufRead;
use std::io::{self};

use jade_core::piece::Piece;
use jade_fumen::Fumen;
use jade_pattern::Pattern;

#[allow(clippy::cast_precision_loss)]
fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [pattern, dump] = args.as_slice() else {
        return Err("usage: jade_stats <PATTERN> <DUMP.tsv>".into());
    };
    let queues = pattern.parse::<Pattern>()?.expand();
    let keys: Vec<String> = queues.iter().map(|q| queue_text(q)).collect();

    let wanted: HashSet<&str> = keys.iter().map(String::as_str).collect();
    let mut trees: HashMap<String, String> = HashMap::with_capacity(keys.len());
    for line in io::BufReader::new(std::fs::File::open(dump)?).lines() {
        let line = line?;
        let Some((key, tree)) = line.split_once('\t') else {
            continue;
        };
        if wanted.contains(key) {
            trees.insert(key.to_string(), tree.to_string());
        }
    }

    let mut root_sum = 0.0;
    let mut pc_leaves = 0usize;
    let mut unique: HashSet<String> = HashSet::new();
    let mut joined: Option<Fumen> = None;

    for key in &keys {
        let Some(tree) = trees.get(key) else {
            return Err(format!("no row for {key} in {dump}").into());
        };
        root_sum += root_value(tree)?;
        for fumen in leaf_fumens(tree) {
            pc_leaves += 1;
            let mut parsed: Fumen = fumen.parse()?;
            for page in &mut parsed.pages {
                page.comment = None;
            }
            let stripped = parsed.encode()?;
            if unique.contains(&stripped) {
                continue;
            }
            match &mut joined {
                Some(all) => all.pages.extend(parsed.pages),
                None => joined = Some(parsed),
            }
            unique.insert(stripped);
        }
    }

    let joined = match joined {
        Some(fumen) => fumen.encode()?,
        None => String::new(),
    };
    println!(
        "{}\t{:.2}\t{pc_leaves}\t{}\t{joined}",
        keys.len(),
        root_sum / keys.len() as f64,
        unique.len()
    );
    Ok(())
}

fn queue_text(queue: &[Piece]) -> String {
    queue
        .iter()
        .fold(String::new(), |text, p| format!("{text}{p:?}"))
}

/// The root node's value. The root is the first node in the tree JSON.
fn root_value(tree: &str) -> Result<f64, Box<dyn Error>> {
    let start = tree.find("\"value\":").ok_or("tree without a root value")? + 8;
    let end = tree[start..]
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map_or(tree.len(), |i| start + i);
    Ok(tree[start..end].parse()?)
}

/// The fumen of each PC leaf. Only PC leaves have a `fumen` field in the tree JSON.
fn leaf_fumens(tree: &str) -> impl Iterator<Item = &str> {
    tree.split("\"fumen\":\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
}
