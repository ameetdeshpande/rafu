//! Windows on Arm can present stale or torn geometry under sustained output
//! through a virtual OpenGL adapter. Keep the ordinary asynchronous path on
//! other hosts. RAFU_GL_SYNC=1 forces synchronization, 0 disables it.
use super::*;

#[cfg(windows)]
fn arm_host() -> bool {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, IsWow64Process2};
    let (mut process, mut native) = (0, 0);
    // SAFETY: a current-process pseudo handle and two writable u16 outputs.
    let known = unsafe { IsWow64Process2(GetCurrentProcess(), &mut process, &mut native) };
    cfg!(target_arch = "aarch64") || (known != 0 && native == 0xaa64)
}

#[cfg(any(windows, test))]
fn enabled(setting: Option<&str>, arm: bool) -> bool {
    match setting {
        Some("1") => true,
        Some("0") => false,
        _ => arm,
    }
}

pub(crate) fn sync_gl(_painter: &Painter) {
    #[cfg(windows)]
    {
        static SYNC: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
            enabled(std::env::var("RAFU_GL_SYNC").ok().as_deref(), arm_host())
        });
        if *SYNC {
            fence(_painter);
        }
    }
}

#[cfg(any(windows, test))]
fn fence(painter: &Painter) {
    use eframe::{egui_glow::CallbackFn, glow::HasContext};
    static CALLBACK: std::sync::LazyLock<Arc<CallbackFn>> = std::sync::LazyLock::new(|| {
        Arc::new(CallbackFn::new(|_, renderer| {
            // SAFETY: egui_glow runs this on the rendering thread with its
            // context current. glFinish does not alter drawing state.
            unsafe {
                renderer.gl().finish();
            }
        }))
    });
    painter.add(PaintCallback {
        rect: painter.clip_rect(),
        callback: CALLBACK.clone(),
    });
}

#[cfg(test)]
#[test]
fn synchronization_respects_host_and_override() {
    assert!(enabled(None, true));
    assert!(!enabled(None, false));
    assert!(enabled(Some("1"), false));
    assert!(!enabled(Some("0"), true));
    let context = Context::default();
    let out = context.run(Default::default(), |ctx| fence(&ctx.debug_painter()));
    assert!(
        context
            .tessellate(out.shapes, out.pixels_per_point)
            .iter()
            .any(|p| matches!(p.primitive, epaint::Primitive::Callback(_)))
    );
}
