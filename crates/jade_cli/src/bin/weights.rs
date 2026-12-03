use jade_core::piece::Piece;
use jade_pattern::Pattern;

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
            let xx = Piece::ALL
                .iter()
                .map(|x| Pattern::parse(&format!("{x}*p{}", 7 - 1)).unwrap())
                // .flatten()
                .map(weight)
                .collect::<Vec<_>>();
            let m = xx.iter().max().unwrap();
            println!(
                "null\t{}",
                xx.iter()
                    .map(|x| (m - x).to_string())
                    .collect::<Vec<_>>()
                    .join("\t")
            );
        };
        ($l:literal) => {
            for c in Pattern::parse(&format!("*c{}", $l - 1))? {
                let xx = Piece::ALL
                    .iter()
                    .map(|x| Pattern::parse(&format!("{x}[{c}]!*p{}", 7 - $l)).unwrap())
                    // .flatten()
                    .map(weight)
                    .collect::<Vec<_>>();
                let m = xx.iter().max().unwrap();
                println!(
                    "{c}\t{}",
                    xx.iter()
                        .map(|x| (m - x).to_string())
                        .collect::<Vec<_>>()
                        .join("\t")
                );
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

    Ok(())
}

pub fn weight(p: Pattern) -> usize {
    p.expand().len()
}
