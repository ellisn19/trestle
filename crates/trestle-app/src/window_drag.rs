use gpui::Window;
use objc2::msg_send;
use objc2::runtime::AnyObject;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub fn set_window_draggable(window: &Window, draggable: bool) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let view = handle.ns_view.cast::<AnyObject>().as_ptr();
    unsafe {
        let native_window: *mut AnyObject = msg_send![view, window];
        let _: () = msg_send![native_window, setMovable: draggable];
    }
}
