//! Fallback stub backend for non-Windows targets.
//!
//! Future Linux (X11/Wayland) or custom OS backends can implement `PlatformBackend`
//! in a sibling module without modifying any rendering, PNG, layout, or widget code.

use crate::platform::{AppHandler, PlatformBackend, PlatformError, WindowConfig};
use crate::resource::ProcessMetrics;

/// Placeholder native backend on platforms where a native windowing backend is not yet wired.
pub struct StubBackend;

impl PlatformBackend for StubBackend {
    fn run(
        &mut self,
        _config: WindowConfig,
        _handler: &mut dyn AppHandler,
    ) -> Result<(), PlatformError> {
        Err(PlatformError::BackendUnavailable(
            "Native windowing is currently implemented for Windows; use HeadlessBackend on this target.".into(),
        ))
    }
}

/// Non-Windows platforms honestly report OS-specific Win32 metrics as unavailable (`None`).
pub fn query_stub_process_metrics() -> ProcessMetrics {
    ProcessMetrics::default()
}
