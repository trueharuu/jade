use jade_core::board::Board;
use jade_core::piece::Piece;
use jade_pattern::Pattern;
use jade_solve::percent::percent;
use jade_solve::saves::Saves;
use std::io::Write as _;

pub fn weight(p: Pattern) -> usize {
    percent(Board::empty(), p.into_iter(), Saves::empty(), true, true).0 as usize
}

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    // weights generator
    //
    // should be a table similar to hydras `weights.txt`
    // each row is the "residue" for the next pc,
    // and each column is for the held piece in IJLOSTZ order
    //
    // in hydra the weights are lower=better, so after
    // generating we need to invert them and add max(row) to each row
    //
    // these weights will be determined by
    // the amount of queues on it that can reach any 2-line PC

    macro_rules! ge {
        (1) => {
            print!("null");
            std::io::stdout().flush()?;
            for x in Piece::ALL {
                let pattern = Pattern::parse(&format!("{x}*p{}", 7 - 1)).unwrap();
                print!("\t{}", weight(pattern));
            }
            println!();
        };
        ($l:literal) => {
            for c in Pattern::parse(&format!("*c{}", $l - 1))? {
                print!("{c}");
                std::io::stdout().flush()?;
                for x in Piece::ALL {
                    let pattern = Pattern::parse(&format!("{x}[{c}]!*p{}", 7 - $l)).unwrap();
                    print!("\t{}", weight(pattern));
                }
                println!();
            }
        };
    }
    // 1st
    ge!(7);
    // 2nd
    ge!(4);
    // 3rd
    ge!(1);
    // 4th
    ge!(5);
    // 5th
    ge!(2);
    // 6th
    ge!(6);
    // 7th
    ge!(3);

    // println!("{}", weight(Pattern::parse("O*p4").unwrap()));

    Ok(())
}
