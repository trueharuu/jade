use jade_graph::compute;

pub fn main() -> std::io::Result<()> {
    compute::forward("graph")?;
    Ok(())
}
