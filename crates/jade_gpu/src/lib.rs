//! GPU movegen. Runs on any adapter that wgpu finds.

/// The first hardware adapter wgpu finds, or `None` when no GPU is usable.
///
/// Software adapters are rejected, so the GPU path never runs on the CPU.
#[must_use]
pub fn request_adapter() -> Option<wgpu::Adapter> {
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .ok()?;
    (adapter.get_info().device_type != wgpu::DeviceType::Cpu).then_some(adapter)
}

#[cfg(test)]
mod tests {
    use super::request_adapter;

    #[test]
    fn hardware_adapter_is_reported_or_skipped() {
        let Some(adapter) = request_adapter() else {
            eprintln!("no hardware GPU adapter found, test skipped");
            return;
        };
        println!("{:?}", adapter.get_info());
    }
}
