#[path = "../scripts/frame_gate.rs"]
mod gate;

use gate::FrameGate;

#[test]
fn a_busy_player_sends_only_the_latest_frame_after_a_pause() {
    let mut gate = FrameGate::new();
    let mut uploads = Vec::new();
    let mut latest = 0;
    for frame in 1..=50_000 {
        latest = frame;
        if gate.offer(1) {
            uploads.push(frame);
        }
    }
    assert_eq!(uploads, [1]);
    // No more decoder events. A paint reply must flush the last frame.
    if gate.painted(1) && gate.offer(1) {
        uploads.push(latest);
    }
    assert_eq!(uploads, [1, 50_000]);
    assert!(!gate.painted(1));
    assert!(gate.offer(1));
}

#[test]
fn old_paint_replies_cannot_unlock_another_player_or_size() {
    let mut gate = FrameGate::new();
    assert!(gate.offer(1));
    assert!(!gate.offer(1));
    assert!(gate.offer(2));
    assert!(!gate.painted(1));
    assert!(!gate.offer(2));
    assert!(gate.painted(2));
    assert!(!gate.painted(2));
    assert!(gate.offer(2));
    let mut reset = FrameGate::new();
    assert!(!reset.painted(2));
    assert!(reset.offer(3));
}
