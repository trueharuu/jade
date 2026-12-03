use std::path::PathBuf;

use clap::Parser;
use clap::Subcommand;
use jade_graph::compute;
use jade_graph::graph::MAX_PIECES;

#[derive(Parser)]
struct Cli {
    #[arg(short, long, default_value = "graph")]
    dir: PathBuf,
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    Forward {
        #[arg(long, default_value_t = 1)]
        from: usize,
        #[arg(long)]
        to: Option<usize>,
    },
    Backward {
        #[arg(long)]
        from: Option<usize>,
        #[arg(long, default_value_t = 0)]
        to: usize,
    },
    Build {
        #[arg(short, long, default_value = "graph.bin")]
        out: PathBuf,
    },
    Stats,
}

fn main() -> std::io::Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Command::Stats => {
            // want:
            // nodes in graph
            // edges in graph
            // average edges per node
            // N_k, number of nodes of depth N
        }
        Command::Forward { from, to } => {
            compute::forward(cli.dir, from, to.unwrap_or(MAX_PIECES))?;
        }
        Command::Backward { from, to } => {
            compute::backward(cli.dir, from.unwrap_or(MAX_PIECES - 1), to)?;
        }
        Command::Build { out } => {
            let graph = compute::build(&cli.dir)?;
            compute::write_graph(out, &graph)?;
        }
    }
    Ok(())
}
