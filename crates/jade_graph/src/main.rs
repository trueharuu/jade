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
            let graph = compute::build(&cli.dir)?;
            let stats = compute::stats(&graph);
            println!("nodes in graph: {}", stats.nodes);
            println!("edges in graph: {}", stats.edges);
            println!(
                "average edges per node: {:.6}",
                stats.average_edges_per_node
            );
            for (k, count) in stats.depth_counts.iter().enumerate() {
                let d = stats.depth_average_out_degree[k];
                println!("N_{k}: {count}, d_{k}: {d:.6}");
            }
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
