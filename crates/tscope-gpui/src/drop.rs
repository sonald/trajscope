//! Files dropped on a window (06 M6-10), for the app and for a reader window of its own.
//!
//! Not with gpui's `on_drop`: it asks whether the element is hovered, and after a key press
//! (both apps are driven by keys) nothing counts as hovered until the mouse moves; a file
//! dragged in moves no mouse, so the drop would be lost. Instead the paths are kept while they
//! are dragged over the window, and taken when the button is let go while the drag is still on.
//! A drag that leaves the window forgets them, so a later click never opens them.

use gpui_kit::*;

/// `el` takes files dropped anywhere on it: `slot` keeps the paths while they are dragged,
/// `dropped` gets them when they are let go.
pub fn drop_target<V: 'static>(
    el: Div,
    cx: &mut Context<V>,
    slot: fn(&mut V) -> &mut Option<ExternalPaths>,
    dropped: fn(&mut V, &ExternalPaths, &mut Window, &mut Context<V>),
) -> Div {
    let me = cx.entity().downgrade();
    el.on_drag_move(cx.listener(move |this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
        *slot(this) = Some(ev.drag(cx).clone());
    }))
    .child(
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let gone = me.clone();
                window.on_mouse_event(move |ev: &FileDropEvent, _, _, cx| {
                    if matches!(ev, FileDropEvent::Exited | FileDropEvent::Ended) {
                        let _ = gone.update(cx, |this, _| *slot(this) = None);
                    }
                });
                let me = me.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let _ = me.update(cx, |this, cx| {
                        let Some(paths) = slot(this).take() else { return };
                        if cx.has_active_drag() {
                            cx.stop_active_drag(window);
                            cx.stop_propagation();
                            dropped(this, &paths, window, cx);
                        }
                    });
                });
            },
        )
        .absolute()
        .size_0(),
    )
}
