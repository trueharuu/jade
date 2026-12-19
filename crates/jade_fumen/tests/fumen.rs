//! Vectors from tetris-fumen's tests, the slides, and round trips.

use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_fumen::Cell;
use jade_fumen::Error;
use jade_fumen::Field;
use jade_fumen::Fumen;
use jade_fumen::Mino;
use jade_fumen::Page;

fn decode(text: &str) -> Fumen {
    text.parse().expect("valid fumen")
}

#[test]
fn single_locked_piece() {
    let fumen = decode("v115@vhARQJ");
    assert_eq!(fumen.pages.len(), 1);
    let page = &fumen.pages[0];
    assert_eq!(
        page.piece,
        Some(Mino {
            piece: Piece::I,
            rot: 0,
            col: 4,
            row: 0,
        })
    );
    assert!(page.lock && !page.mirror);
    let glued = fumen.unglue().expect("fits");
    for x in 3..7 {
        assert_eq!(glued.pages[0].field.get(x, 0), Cell::I);
    }
    assert_eq!(decode(&fumen.encode().expect("fits")), fumen);
}

#[test]
fn empty_locked_page() {
    let fumen = decode("v115@vhAAgH");
    assert_eq!(fumen.pages.len(), 1);
    assert_eq!(fumen.pages[0].piece, None);
    assert_eq!(decode(&fumen.encode().expect("fits")), fumen);
}

#[test]
fn unlocked_page() {
    let fumen = decode("v115@vhAAgl");
    assert!(!fumen.pages[0].lock);
}

#[test]
fn mirror_changes_the_next_field() {
    let fumen = decode("v115@RhA8IeB8HeC8GeAQLvhAAAA");
    assert_eq!(fumen.pages.len(), 2);
    let first = &fumen.pages[0];
    assert!(first.mirror);
    assert_eq!(first.field.get(0, 0), Cell::Grey);
    assert_eq!(first.field.get(1, 0), Cell::Grey);
    assert_eq!(first.field.get(0, 1), Cell::Grey);
    let second = &fumen.pages[1];
    assert!(!second.mirror);
    assert_eq!(second.field.get(8, 0), Cell::Grey);
    assert_eq!(second.field.get(9, 0), Cell::Grey);
    assert_eq!(second.field.get(9, 1), Cell::Grey);
    assert_eq!(second.field.get(0, 0), Cell::Empty);
}

#[test]
fn comment_is_read_and_the_page_decodes() {
    let fumen = decode("v115@vhGSSYXAFLDmClcJSAVDEHBEooRBMoAVBUtfBAXsBAAANrBmnBAAAAAA");
    assert_eq!(fumen.pages[0].comment.as_deref(), Some("#Q=[](L)TSJ"));
}

#[test]
fn url_and_separators_are_ignored() {
    let plain = decode("v115@vhARQJ");
    assert_eq!(decode("https://fumen.zui.jp/?v115@vhARQJ&dummy=1"), plain);
    assert_eq!(decode("v115@vh?ARQ J"), plain);
}

#[test]
fn axis_offsets_round_trip() {
    for piece in Piece::ALL {
        for rot in 0..4 {
            let mino = Mino {
                piece,
                rot,
                col: 5,
                row: 5,
            };
            let fumen = Fumen {
                pages: vec![Page {
                    piece: Some(mino),
                    ..Page::default()
                }],
            };
            let back = decode(&fumen.encode().expect("fits"));
            assert_eq!(back.pages[0].piece, Some(mino), "{piece:?} {rot}");
        }
    }
}

/// Row 0 has cols 2..=9 filled. An O at cols 0 and 1 fills it.
fn one_line_start() -> Field {
    Field::from_board(Board::<4>::from_bits(0b11_1111_1100))
}

#[test]
fn unglue_keeps_cleared_rows() {
    let o = Mino {
        piece: Piece::O,
        rot: 0,
        col: 0,
        row: 0,
    };
    let glued = Fumen::glue(one_line_start(), &[o]).expect("fits");
    assert_eq!(glued.pages.len(), 1);
    let picture = glued.unglue().expect("fits").pages[0].field;
    assert_eq!(picture.get(0, 0), Cell::O);
    assert_eq!(picture.get(1, 0), Cell::O);
    assert_eq!(picture.get(2, 0), Cell::Grey);
    assert_eq!(picture.get(9, 0), Cell::Grey);
    // The upper half of the O sits on row 1, above the kept row.
    assert_eq!(picture.get(0, 1), Cell::O);
    assert_eq!(picture.get(2, 1), Cell::Empty);
}

#[test]
fn unglue_stacks_later_pieces_above_kept_rows() {
    let o = Mino {
        piece: Piece::O,
        rot: 0,
        col: 0,
        row: 0,
    };
    // After the O clears row 0, this I lies on the old row 1.
    let i = Mino {
        piece: Piece::I,
        rot: 0,
        col: 4,
        row: 0,
    };
    let glued = Fumen::glue(one_line_start(), &[o, i]).expect("fits");
    assert_eq!(decode(&glued.encode().expect("fits")), glued);
    let picture = glued.unglue().expect("fits").pages[0].field;
    for x in 3..7 {
        assert_eq!(picture.get(x, 1), Cell::I);
        assert_eq!(picture.get(x, 0), Cell::Grey);
    }
}

#[test]
fn glue_rejects_a_piece_off_the_field() {
    let i = Mino {
        piece: Piece::I,
        rot: 0,
        col: 9,
        row: 0,
    };
    assert!(Fumen::glue(Field::default(), &[i]).is_err());
}

#[test]
fn board_round_trip_and_height_check() {
    let board = Board::<4>::from_bits(0b1011 | 1 << 35);
    let field = Field::from_board(board);
    assert_eq!(field.board::<4>().expect("fits"), board);
    assert_eq!(
        Field::from_board(Board::<6>::from_bits(1 << 55)).board::<4>(),
        Err(Error::TooTall { row: 5 })
    );
}

#[test]
fn random_round_trip() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for _ in 0..200 {
        let mut pages = Vec::new();
        for _ in 0..=next(6) {
            let field = Field::from_board(Board::<6>::from_bits(next(1 << 60)));
            let piece = (next(2) == 0).then(|| Mino {
                piece: Piece::ALL[usize::try_from(next(7)).expect("index is below 7")],
                rot: u8::try_from(next(4)).expect("rotation is below 4"),
                col: 2 + i8::try_from(next(6)).expect("column is below 6"),
                row: 3 + i8::try_from(next(16)).expect("row is below 16"),
            });
            pages.push(Page {
                field,
                piece,
                lock: next(2) == 0,
                raise: next(2) == 0,
                mirror: next(2) == 0,
                comment: None,
            });
        }
        let fumen = Fumen { pages };
        let text = fumen.encode().expect("pieces fit");
        assert_eq!(decode(&text), fumen, "{text}");
    }
}

#[test]
fn errors() {
    assert_eq!("hello".parse::<Fumen>(), Err(Error::Version));
    assert_eq!(
        "v110@vhAAgH".parse::<Fumen>(),
        Err(Error::Unsupported("v110 fields"))
    );
    assert!(matches!(
        "v115@vh!AgH".parse::<Fumen>(),
        Err(Error::Character { .. })
    ));
    assert_eq!("v115@vh".parse::<Fumen>(), Err(Error::Truncated));
}

/// Pivots of tetris-fumen's test vectors, as `(col, row)` of the jade pivot.
#[test]
fn tetris_fumen_operations() {
    let vector = decode("v115@vhGSSYXAFLDmClcJSAVDEHBEooRBMoAVBUtfBAXsBAAANrBmnBAAAAAA");
    let at = |page: usize| vector.pages[page].piece.expect("page has a piece");
    assert_eq!(
        (at(0).piece, at(0).rot, at(0).col, at(0).row),
        (Piece::L, 0, 8, 0)
    );
    assert_eq!(
        (at(1).piece, at(1).rot, at(1).col, at(1).row),
        (Piece::S, 0, 6, 0)
    );
    assert_eq!(
        (at(3).piece, at(3).rot, at(3).col, at(3).row),
        (Piece::T, 1, 4, 1)
    );
    assert_eq!(
        (at(4).piece, at(4).rot, at(4).col, at(4).row),
        (Piece::J, 2, 7, 2)
    );

    let lock = decode("v115@vhCWSYVAFLDmClcJSAVDEHBEooRBKoAVB6AAAAUoBT?pB");
    let at = |page: usize| lock.pages[page].piece.expect("page has a piece");
    assert_eq!(
        (at(0).piece, at(0).rot, at(0).col, at(0).row),
        (Piece::J, 0, 8, 0)
    );
    assert_eq!(
        (at(1).piece, at(1).rot, at(1).col, at(1).row),
        (Piece::Z, 0, 8, 1)
    );
    assert_eq!(
        (at(2).piece, at(2).rot, at(2).col, at(2).row),
        (Piece::O, 0, 0, 0)
    );
}

#[test]
fn comment_round_trip() {
    let text = "TSD+2 PC 50% of %, 1 to ~ and a 5-character tail";
    let fumen = Fumen {
        pages: vec![
            Page {
                field: Field::from_board(Board::<4>::from_bits(0b1)),
                piece: Some(Mino {
                    piece: Piece::T,
                    rot: 0,
                    col: 4,
                    row: 1,
                }),
                lock: true,
                comment: Some(text.to_string()),
                ..Page::default()
            },
            Page {
                comment: Some(String::new()),
                ..Page::default()
            },
        ],
    };
    let encoded = fumen.encode().expect("fits");
    assert_eq!(decode(&encoded), fumen);
}

#[test]
fn comment_rejects_non_ascii_and_long_text() {
    let page = |comment: String| Fumen {
        pages: vec![Page {
            comment: Some(comment),
            ..Page::default()
        }],
    };
    assert_eq!(
        page("é".to_string()).encode(),
        Err(Error::Unsupported("non-ASCII comment"))
    );
    assert_eq!(
        page("a".repeat(4096)).encode(),
        Err(Error::Unsupported("long comment"))
    );
    assert!(page("a".repeat(4095)).encode().is_ok());
}

#[test]
fn raise_moves_the_field_up_after_the_lock() {
    // The field of page 1 is what page 0 leaves after its raise.
    let fumen = Fumen {
        pages: vec![
            Page {
                field: Field::from_board(Board::<4>::from_bits(1)),
                lock: true,
                raise: true,
                ..Page::default()
            },
            Page {
                field: Field::from_board(Board::<4>::from_bits(1 << 10)),
                ..Page::default()
            },
        ],
    };
    let back = decode(&fumen.encode().expect("fits"));
    assert_eq!(back, fumen);
    assert_eq!(back.pages[1].field.get(0, 1), Cell::Grey);
    assert!(decode("v115@vhAAgh").pages[0].raise);
}
