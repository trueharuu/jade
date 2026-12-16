//! WGSL source for `lanes::<H, 1, P>` in `jade_nav::movegen`.
//!
//! WGSL has no `u64`, so a board is a `vec2<u32>` of low and high words. Every mask, shift
//! and kick is a literal in the source, so one module covers one piece at one height.

use std::fmt::Write as _;

use jade_core::piece::KickTable;
use jade_core::piece::MASK;
use jade_core::piece::PIVOT;
use jade_core::piece::Piece;
use jade_core::piece::kick_table;

const PRELUDE: &str = "
@group(0) @binding(0) var<storage, read> boards: array<vec2<u32>>;

fn shl(a: vec2<u32>, n: u32) -> vec2<u32> {
    if n == 0u { return a; }
    if n >= 32u { return vec2<u32>(0u, a.x << (n - 32u)); }
    return vec2<u32>(a.x << n, (a.y << n) | (a.x >> (32u - n)));
}

fn shr(a: vec2<u32>, n: u32) -> vec2<u32> {
    if n == 0u { return a; }
    if n >= 32u { return vec2<u32>(a.y >> (n - 32u), 0u); }
    return vec2<u32>((a.x >> n) | (a.y << (32u - n)), a.y >> n);
}

fn nz(a: vec2<u32>) -> bool {
    return any(a != vec2<u32>(0u));
}
";

const MAIN: &str = "
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) groups: vec3<u32>) {
    let i = id.y * groups.x * 64u + id.x;
    if i >= arrayLength(&boards) { return; }
    let board = boards[i];
";

/// Threads per workgroup, as `MAIN` declares.
pub const WORKGROUP: u32 = 64;

/// Three sky rows of ten columns each. No kick drops more than three rows.
const SKY_ROWS: u64 = 0x10_0401;

fn lit(v: u64) -> String {
    format!("vec2<u32>({:#x}u, {:#x}u)", v & 0xffff_ffff, v >> 32)
}

fn shift(e: &str, by: i32) -> String {
    match by.signum() {
        0 => e.to_owned(),
        1 => format!("shl({e}, {by}u)"),
        _ => format!("shr({e}, {}u)", -by),
    }
}

fn cells(piece: usize, rot: usize) -> impl Iterator<Item = i32> {
    let mask = MASK[piece][rot];
    (0..64).filter(move |b| mask >> b & 1 == 1)
}

fn widest(piece: usize, rot: usize) -> i32 {
    cells(piece, rot).map(|b| b % 10).max().unwrap_or(0)
}

fn top(piece: usize, rot: usize) -> i32 {
    cells(piece, rot).map(|b| b / 10).max().unwrap_or(0)
}

fn band(h: i32, lo: i32, hi: i32) -> u64 {
    let rows = ((1 << (10 * h)) - 1) / 0x3ff;
    (((1 << (hi - lo + 1)) - 1) << lo) * rows
}

fn sky(h: i32, row: i32) -> u64 {
    !((1 << (10 * (h - row))) - 1)
}

fn kick_shift(piece: usize, from: usize, to: usize, (dx, dy): (i8, i8)) -> (i32, i32) {
    let (pxf, pyf) = PIVOT[piece][from];
    let (pxt, pyt) = PIVOT[piece][to];
    (i32::from(dx + pxf - pxt), i32::from(dy + pyf - pyt))
}

/// Column range `lo..=hi` of origins that stay on the board after a column shift `dc`.
fn kept_columns(piece: usize, to: usize, dc: i32) -> (i32, i32) {
    ((-dc).max(0), (9 - widest(piece, to) - dc).min(9))
}

fn step(h: i32, e: &str, dx: i32, dy: i32) -> String {
    let kept = band(h, (-dx).max(0), 9 - dx.max(0));
    shift(&format!("({e} & {})", lit(kept)), dy * 10 + dx)
}

fn sky_landing(h: i32, piece: usize, to: usize, dc: i32, dr: i32) -> u64 {
    let (lo, hi) = kept_columns(piece, to, dc);
    if dr <= 0 || lo > hi {
        return 0;
    }
    let cols = ((1u64 << (hi - lo + 1)) - 1) << lo;
    (h - dr..h).fold(0, |acc, row| acc | cols << (10 * row))
}

/// Free columns, fit masks and the origins that a rise from the sky reaches.
fn seeds(s: &mut String, h: i32, p: usize, src: impl Fn(usize) -> usize) {
    let _ = writeln!(s, "var above = {}; var open = {};", lit(0x3ff), lit(0));
    for row in (0..h).rev() {
        let _ = writeln!(
            s,
            "above = above & {} & {}; open = open | {};",
            shift("free", -10 * row),
            lit(0x3ff),
            shift("above", 10 * row),
        );
    }
    s.push_str("var fit: array<vec2<u32>, 4>;\nvar reach: array<vec2<u32>, 4>;\n");
    for rot in 0..4 {
        let mut e = lit(band(h, 0, 9 - widest(p, src(rot))));
        for b in cells(p, src(rot)) {
            let _ = write!(e, " & ({} | {})", shift("free", -b), lit(sky(h, b / 10)));
        }
        let _ = writeln!(s, "fit[{rot}] = {e};");
    }
    for rot in 0..4 {
        let mask = MASK[p][src(rot)];
        let tops = mask & !(mask >> 10);
        let mut e = format!("fit[{}]", src(rot));
        for b in cells(p, src(rot)).filter(|b| tops >> b & 1 == 1) {
            let _ = write!(e, " & ({} | {})", shift("open", -b), lit(sky(h, b / 10)));
        }
        let _ = writeln!(s, "reach[{rot}] = {e};");
    }
}

/// Origins that a kick reaches from a piece fully above the board. See `sky_kicks`.
fn sky_kicks(s: &mut String, h: i32, p: usize, kicks: &KickTable) {
    s.push_str("var pending: vec2<u32>; var live: vec2<u32>; var landed: vec2<u32>;\n");
    for (from, targets) in kicks.iter().enumerate() {
        let from_cols = (1u64 << (10 - widest(p, from))) - 1;
        for (to, list) in targets.iter().enumerate() {
            let _ = writeln!(s, "pending = {};", lit(from_cols * SKY_ROWS));
            for &kick in *list {
                let (dc, dr) = kick_shift(p, from, to, kick);
                let (lo, hi) = kept_columns(p, to, dc);
                if lo > hi {
                    continue;
                }
                let cols = ((1u64 << (hi + 1)) - (1 << lo)) * SKY_ROWS;
                let below = (1u64 << (10 * (-dr).max(0))) - 1;
                let by = 10 * (h + dr) + dc;
                let _ = writeln!(
                    s,
                    "live = pending & {}; landed = {} & fit[{to}]; reach[{to}] |= landed; \
                     pending = pending & ~((live & {}) | {});",
                    lit(cols),
                    shift(&format!("(live & {})", lit(below)), by),
                    lit(!below),
                    shift("landed", -by),
                );
            }
        }
    }
}

/// The fixpoint loop: moves within each rotation, then kicks between rotations.
fn search(s: &mut String, h: i32, p: usize, rots: usize, kicks: Option<&KickTable>) {
    let unmet = (0..4)
        .map(|r| format!("nz((reach[{r}] & want[{r}]) ^ want[{r}])"))
        .collect::<Vec<_>>()
        .join(" || ");
    let _ = writeln!(
        s,
        "var frontier = reach;\nloop {{\n\
         if !(nz(frontier[0] | frontier[1] | frontier[2] | frontier[3]) && ({unmet})) {{ break; }}\n\
         var next: array<vec2<u32>, 4>;\nvar grown = frontier;"
    );
    for rot in 0..rots {
        let _ = writeln!(
            s,
            "{{ var work = frontier[{rot}]; loop {{\n\
             let moved = {} | {} | {};\n\
             let fresh = moved & fit[{rot}] & ~reach[{rot}];\n\
             if !nz(fresh) {{ break; }}\n\
             reach[{rot}] |= fresh; grown[{rot}] |= fresh; work = fresh;\n}} }}",
            step(h, "work", -1, 0),
            step(h, "work", 1, 0),
            step(h, "work", 0, -1),
        );
    }
    for (from, targets) in kicks.into_iter().flatten().enumerate() {
        let _ = writeln!(s, "if nz(grown[{from}]) {{");
        for (to, list) in targets.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
            let _ = writeln!(s, "{{ var pending = grown[{from}];");
            // A kick on an empty `pending` changes nothing, so this equals the CPU's early exit.
            for &kick in *list {
                let (dc, dr) = kick_shift(p, from, to, kick);
                let _ = writeln!(
                    s,
                    "if nz(pending) {{ let landed = {} & fit[{to}]; next[{to}] |= landed; \
                     pending = pending & ~{} & {}; }}",
                    step(h, "pending", dc, dr),
                    step(h, "landed", -dc, -dr),
                    lit(!sky_landing(h, p, to, dc, dr)),
                );
            }
            s.push_str("}\n");
        }
        s.push_str("}\n");
    }
    s.push_str(
        "for (var r = 0u; r < 4u; r++) { next[r] &= ~reach[r]; reach[r] |= next[r]; }\n\
         frontier = next;\n}\n",
    );
}

/// What the kernel writes for each board.
#[derive(Clone, Copy)]
pub enum Output {
    /// Four pivot boards, as `placements` returns.
    Pivots,
    /// One `u32`: the number of distinct cell sets.
    Count,
}

/// The search for `piece` on the WGSL value `board`. Leaves `reach` and `want` in scope.
fn body(s: &mut String, h: i32, piece: Piece) {
    let kicks = kick_table(piece);
    let rots = if piece == Piece::O { 1 } else { 4 };
    let src = |rot: usize| rot.min(rots - 1);
    let p = piece as usize;
    s.push_str("let free = ~board;\n");
    seeds(s, h, p, src);
    if let Some(kicks) = kicks {
        sky_kicks(s, h, p, kicks);
    }
    s.push_str("var want: array<vec2<u32>, 4>;\n");
    for rot in 0..4 {
        let r = src(rot);
        let inside = (h - top(p, r)).max(0);
        let _ = writeln!(
            s,
            "want[{rot}] = fit[{r}] & {} & ~{};",
            lit((1 << (10 * inside)) - 1),
            shift(&format!("fit[{r}]"), 10),
        );
    }
    search(s, h, p, rots, kicks);
}

/// Declares `o{leader}`, the origin set of each distinct mask. Returns the leaders.
///
/// Equal cells need an equal mask and an equal origin, so rotations with one mask share one
/// origin set. `reach` holds origins, so no pivot shift is needed.
fn origins(s: &mut String, piece: Piece) -> Vec<usize> {
    let src = |rot: usize| if piece == Piece::O { 0 } else { rot };
    let masks = MASK[piece as usize];
    let mut leaders = Vec::new();
    for (leader, mask) in masks.iter().enumerate() {
        if masks[..leader].contains(mask) {
            continue;
        }
        let union = (leader..4)
            .filter(|&r| masks[r] == *mask)
            .map(|r| format!("(reach[{0}] & want[{0}])", src(r)))
            .collect::<Vec<_>>()
            .join(" | ");
        let _ = writeln!(s, "let o{leader} = {union};");
        leaders.push(leader);
    }
    leaders
}

fn popcount(leaders: &[usize]) -> String {
    leaders
        .iter()
        .map(|l| format!("countOneBits(o{l}.x) + countOneBits(o{l}.y)"))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// The kernel for `piece` at height `h`.
pub fn source(h: usize, piece: Piece, output: Output) -> String {
    let h = i32::try_from(h).expect("height fits in i32");
    let mut s = match output {
        Output::Pivots => "@group(0) @binding(1) var<storage, read_write> out: array<vec2<u32>>;",
        Output::Count => "@group(0) @binding(1) var<storage, read_write> out: array<u32>;",
    }
    .to_owned();
    s.push_str(PRELUDE);
    s.push_str(MAIN);
    body(&mut s, h, piece);
    match output {
        Output::Pivots => {
            let rots = if piece == Piece::O { 1 } else { 4 };
            for (rot, &(px, py)) in PIVOT[piece as usize].iter().enumerate() {
                let r = rot.min(rots - 1);
                let pivot = i32::from(py.unsigned_abs()) * 10 + i32::from(px.unsigned_abs());
                let _ = writeln!(
                    s,
                    "out[i * 4u + {rot}u] = {};",
                    shift(&format!("(reach[{r}] & want[{r}])"), pivot)
                );
            }
        }
        Output::Count => {
            let leaders = origins(&mut s, piece);
            let _ = writeln!(s, "out[i] = {};", popcount(&leaders));
        }
    }
    s.push_str("}\n");
    s
}

/// The kernel for `first` then `second` at height `h`. Writes the child count and the leaf
/// count of each board.
pub fn two_ply_source(h: usize, first: Piece, second: Piece) -> String {
    let hi = i32::try_from(h).expect("height fits in i32");
    let mut s = "@group(0) @binding(1) var<storage, read_write> out: array<u32>;".to_owned();
    s.push_str(PRELUDE);

    // `Board::clearshift`, unrolled.
    s.push_str(
        "fn clearshift(board: vec2<u32>) -> vec2<u32> {\n\
         var rest = vec2<u32>(0u); var kept = 0u;\n",
    );
    for row in 0..hi {
        let _ = writeln!(
            s,
            "{{ let row = {} & {}; if any(row != {1}) {{ rest |= shl(row, 10u * kept); kept += 1u; }} }}",
            shift("board", -10 * row),
            lit(0x3ff),
        );
    }
    let _ = writeln!(
        s,
        "let full = 10u * ({h}u - kept);\n\
         return ~shl(vec2<u32>(0xffffffffu), full) | shl(rest, full);\n}}"
    );

    s.push_str("fn count(board: vec2<u32>) -> u32 {\n");
    body(&mut s, hi, second);
    let leaders = origins(&mut s, second);
    let _ = writeln!(s, "return {};\n}}", popcount(&leaders));

    s.push_str(MAIN);
    body(&mut s, hi, first);
    s.push_str("var children = 0u; var leaves = 0u;\n");
    for leader in origins(&mut s, first) {
        let _ = writeln!(
            s,
            "{{ var bits = o{leader}; loop {{\n\
             if !nz(bits) {{ break; }}\n\
             let at = select(32u + countTrailingZeros(bits.y), countTrailingZeros(bits.x), bits.x != 0u);\n\
             leaves += count(clearshift(board | shl({}, at)));\n\
             children += 1u;\n\
             if bits.x != 0u {{ bits.x &= bits.x - 1u; }} else {{ bits.y &= bits.y - 1u; }}\n\
             }} }}",
            lit(MASK[first as usize][leader]),
        );
    }
    s.push_str("out[i * 2u] = children; out[i * 2u + 1u] = leaves;\n}\n");
    s
}
