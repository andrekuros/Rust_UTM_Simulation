//! Kinematic propagation and loss-of-separation.
//!
//! [`StepKernel`] is one launch over structure-of-arrays position, velocity,
//! and command buffers. [`CpuKernel`] is the implementation that runs here.
//! A GPU kernel replaces this type and keeps the same buffers. This build
//! machine has no CUDA device, no Vulkan device, and no display, so the
//! fast path is the CPU kernel.

mod cpu;

pub use cpu::CpuKernel;

use crate::types::{CommandBuffers, CraftBuffers, KernelParams};

/// `"cpu"` until a GPU kernel is built and run on a device.
pub const FAST_PATH: &str = "cpu";

pub trait StepKernel {
    /// Integrate one step and return index pairs that lose separation
    /// during the step (including pairs that only meet inside the step).
    fn step(
        &mut self,
        craft: &mut CraftBuffers,
        cmd: &CommandBuffers,
        params: &KernelParams,
    ) -> &[(u32, u32)];
}
