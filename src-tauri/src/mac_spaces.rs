use objc2::MainThreadMarker;
use objc2_app_kit::{NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior as Behavior};

// Order the window on the current desktop *before* Tauri activates the app.
// Otherwise AppKit can switch to the Space containing the previous key window.
pub fn present(window: &NSWindow, picker: bool, _: MainThreadMarker) -> bool {
    let mut behavior = window.collectionBehavior();
    behavior.remove(
        Behavior::FullScreenPrimary
            | Behavior::FullScreenNone
            | Behavior::CanJoinAllSpaces
            | Behavior::MoveToActiveSpace,
    );
    behavior.insert(Behavior::FullScreenAuxiliary);
    if objc2::available!(macos = 13.0) {
        behavior.remove(Behavior::Primary | Behavior::Auxiliary);
        behavior.insert(Behavior::CanJoinAllApplications);
    }

    if picker {
        // All monitor overlays are hidden together when the capture ends.
        window.setLevel(NSStatusWindowLevel);
        window.setCollectionBehavior(behavior | Behavior::CanJoinAllSpaces);
        window.orderFrontRegardless();
    } else {
        if window.isVisible() && !window.isOnActiveSpace() {
            window.orderOut(None);
        }
        if window.isMiniaturized() {
            window.setCollectionBehavior(behavior | Behavior::CanJoinAllSpaces);
            window.deminiaturize(None);
        }
        window.setCollectionBehavior(behavior | Behavior::MoveToActiveSpace);
        window.orderFrontRegardless();
        if !window.isOnActiveSpace() {
            // Temporarily join the active Space, then detach from the others.
            window.setCollectionBehavior(behavior | Behavior::CanJoinAllSpaces);
            window.orderFrontRegardless();
            window.makeKeyWindow();
            window.setCollectionBehavior(behavior | Behavior::MoveToActiveSpace);
        }
    }
    window.isOnActiveSpace()
}
