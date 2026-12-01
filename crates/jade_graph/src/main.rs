fn main() {
    let boards = jade_graph::compute::compute();
    eprintln!("legal boards: {}", boards.len());
}
