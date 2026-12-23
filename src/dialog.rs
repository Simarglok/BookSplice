//! Native file dialogs. On macOS a modal panel must not run inside a winit
//! event handler: winit queues the events that arrive meanwhile, and a click
//! in the panel may spin the run loop in its default mode, where winit runs
//! that queue, finds its handler busy and aborts the app. So the panel opens
//! from the run loop after the current frame, and the answer comes later.
use eframe::egui::Context;
use std::sync::mpsc;

pub struct Dialog<K, T> {
    kind: K,
    rx: mpsc::Receiver<T>,
}

/// Shows a dialog; `run` blocks until it is closed. `kind` says what the
/// answer is for.
pub fn open<K, T: 'static>(
    ctx: &Context,
    kind: K,
    run: impl FnOnce() -> T + 'static,
) -> Dialog<K, T> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    later(move || {
        let _ = tx.send(run());
        ctx.request_repaint();
    });
    Dialog { kind, rx }
}

/// The answer, once the dialog is closed. The slot is then empty again.
pub fn take<K, T>(slot: &mut Option<Dialog<K, T>>) -> Option<(K, T)> {
    let got = match slot.as_ref()?.rx.try_recv() {
        Err(mpsc::TryRecvError::Empty) => return None,
        got => got.ok(),
    };
    let d = slot.take()?;
    got.map(|v| (d.kind, v))
}

#[cfg(target_os = "macos")]
fn later(f: impl FnOnce() + 'static) {
    let f = std::cell::Cell::new(Some(f));
    let block = block2::RcBlock::new(move || {
        if let Some(f) = f.take() {
            f()
        }
    });
    // SAFETY: egui runs on the main thread and the block goes to the main run
    // loop, so it never leaves this thread.
    objc2::MainThreadMarker::new().expect("AppKit main thread");
    unsafe { objc2_foundation::NSRunLoop::mainRunLoop().performBlock(&block) }
}
#[cfg(not(target_os = "macos"))]
fn later(f: impl FnOnce()) {
    f()
}

#[test]
fn answers_once() {
    let (tx, rx) = mpsc::channel();
    let mut slot = Some(Dialog { kind: 'a', rx });
    assert!(take(&mut slot).is_none() && slot.is_some());
    tx.send(5).unwrap();
    assert_eq!(take(&mut slot), Some(('a', 5)));
    assert!(slot.is_none());
    // A dialog that never answered frees the slot.
    let (tx, rx) = mpsc::channel::<u8>();
    drop(tx);
    let mut slot = Some(Dialog { kind: 'b', rx });
    assert!(take(&mut slot).is_none() && slot.is_none());
}
