use std::ffi::c_void;

use objc2_app_kit::{NSWindow, NSWindowButton, NSWindowStyleMask};
use objc2_foundation::NSPoint;

use super::IslandRect;

pub unsafe fn place(ptr: *mut c_void, rect: IslandRect) {
    let window: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
    if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        return;
    }
    let (Some(close), Some(mini), Some(zoom)) = (
        window.standardWindowButton(NSWindowButton::CloseButton),
        window.standardWindowButton(NSWindowButton::MiniaturizeButton),
        window.standardWindowButton(NSWindowButton::ZoomButton),
    ) else {
        return;
    };
    let Some(container) = close.superview().and_then(|v| v.superview()) else {
        return;
    };

    // The title bar container spans from the window top down to the island's bottom.
    let window_height = window.frame().size.height;
    let bar_height = rect.y + rect.height;
    let mut frame = container.frame();
    frame.origin.y = window_height - bar_height;
    frame.size.height = bar_height;
    frame.origin.x = 0.0;
    frame.size.width = window.frame().size.width;
    container.setFrame(frame);

    let size = close.frame().size;
    let step = {
        let d = mini.frame().origin.x - close.frame().origin.x;
        if d > size.width && d < 40.0 { d } else { 20.0 }
    };
    let span = step * 2.0 + size.width;
    let x0 = rect.x + (rect.width - span) / 2.0;
    // AppKit's origin is bottom-left: centre the buttons on the island's height.
    let y = (rect.height - size.height) / 2.0;
    for (i, b) in [close, mini, zoom].iter().enumerate() {
        b.setFrameOrigin(NSPoint { x: (x0 + step * i as f64).round(), y: y.round() });
    }
}
