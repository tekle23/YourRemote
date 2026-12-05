//! Platform engine: capture, colour conversion, and (next) encoding/input.

pub mod capture;
#[cfg(windows)]
pub mod dxgi;
pub mod encoder;
pub mod frame;
#[cfg(windows)]
pub mod input;
pub mod transport;
pub mod windows;
