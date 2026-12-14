use jade_core::board::Board;

pub const COUNT: usize = 256;

/// Random boards with about one row in four full.
pub fn boards<const H: usize>() -> [Board<H>; COUNT] {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    std::array::from_fn(|_| {
        let mut bits = 0;
        for r in 0..H {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let row = if state.trailing_zeros() >= 2 {
                0x3ff
            } else {
                (state >> 8) & 0x3ff
            };
            bits |= row << (10 * r);
        }
        Board::from_bits(bits)
    })
}
