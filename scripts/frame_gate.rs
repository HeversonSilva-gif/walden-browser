// One in-flight upload per software video. The existing frame holder always
// retains the latest pixels, including a final frame received before pause.
// This type holds only the image key and one flag, never a pixel buffer.
pub(crate) struct FrameGate<K> {
    waiting: Option<K>,
    newer: bool,
}

impl<K: Copy + Eq> FrameGate<K> {
    pub(crate) const fn new() -> Self {
        Self {
            waiting: None,
            newer: false,
        }
    }

    pub(crate) fn offer(&mut self, key: K) -> bool {
        if self.waiting == Some(key) {
            self.newer = true;
            return false;
        }
        self.waiting = Some(key);
        self.newer = false;
        true
    }

    // A delayed reply for a resized, replaced or closed player must never
    // release a different image's slot or cause an old frame to be resent.
    pub(crate) fn painted(&mut self, key: K) -> bool {
        if self.waiting != Some(key) {
            return false;
        }
        self.waiting = None;
        std::mem::take(&mut self.newer)
    }
}
