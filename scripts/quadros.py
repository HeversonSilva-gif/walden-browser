"""Bound software video uploads to one per player between paints.

These replacements target only the pinned Servo 0.9.0 sources (MPL-2.0).
The compositor replies after servicing a surface. A hidden surface does not
drain the slot until the embedder paints again. Decoding, audio, element
events, canvas reads, external GL textures and playback clocks are unchanged.
"""
from pathlib import Path

PAINT_PROTOCOL_CRATE = "servo-paint-api-0.9.0"
PAINT_PROTOCOL_SHA256 = "a28fc8cde8cb0e5fab88cda84bdc0b94ab0d3127decf91af9ecd6b8755dfbbf5"
PAINT = "servo-paint-0.9.0"
PAINT_HASH = "3064ec11d6b5f140d12acfc96b5eee186ec23a1c59b8b3c13a23df59354c11d8"

API_PATCH = {"lib.rs": [
    ("    /// Update an existing image registration.",
     """    /// A software video upload with a single paint acknowledgement.
    VideoFrame(ImageKey, ImageDescriptor, GenericSharedMemory, GenericCallback<ImageKey>),
    /// Update an existing image registration."""),
    ("            Self::UpdateImage(image_key, image_desc, _, epoch) => f",
     """            Self::VideoFrame(key, _, _, _) => f.debug_tuple("VideoFrame").field(key).finish(),
            Self::UpdateImage(image_key, image_desc, _, epoch) => f"""),
]}

PAINT_PATCH = {"painter.rs": [
    ("use servo_base::generic_channel::{GenericReceiver, GenericSharedMemory};",
     "use servo_base::generic_channel::{GenericCallback, GenericReceiver, GenericSharedMemory};"),
    ("    animation_image_cache: FxHashMap<ImageKey, Arc<Vec<u8>>>,",
     """    animation_image_cache: FxHashMap<ImageKey, Arc<Vec<u8>>>,
    video_replies: FxHashMap<ImageKey, GenericCallback<ImageKey>>,"""),
    ("            animation_image_cache: FxHashMap::default(),",
     """            animation_image_cache: FxHashMap::default(),
            video_replies: FxHashMap::default(),"""),
    ("        self.send_pending_paint_metrics_messages_after_composite();",
     """        self.send_pending_paint_metrics_messages_after_composite();
        for (key, reply) in self.video_replies.drain() {
            let _ = reply.send(key);
        }"""),
    ("        for update in updates {\n            match update {",
     """        let mut new_video = false;
        for update in updates {
            match update {
                ImageUpdate::VideoFrame(key, desc, pixels, reply) => {
                    self.video_replies.insert(key, reply);
                    let data = SerializableImageData::Raw(pixels);
                    txn.update_image(key, desc, data.into(), &DirtyRect::All);
                    new_video = true;
                },"""),
    ("                    self.animation_image_cache.remove(&key);",
     """                    self.animation_image_cache.remove(&key);
                    self.video_replies.remove(&key);"""),
    ("        }\n\n        self.send_transaction(txn);\n    }\n\n    pub(crate) fn delay_new_frames_for_canvas",
     """        } else if new_video {
            // The last sample after seek or pause may arrive without a new DOM event.
            self.generate_frame(&mut txn, RenderReasons::SCENE);
        }

        self.send_transaction(txn);
    }

    pub(crate) fn delay_new_frames_for_canvas"""),
]}

GATE = Path(__file__).with_name("frame_gate.rs").read_text(encoding="utf-8")
RENDERER = "dom/html/embedded_content/media_elements/media_frame_renderer.rs"
SETUP = """        let source = task_source.clone();
        let weak = weak_video_renderer.clone();
        self.video_reply = GenericCallback::new(move |message| {
            let Ok(key) = message else { return };
            let renderer = weak.clone();
            // Never lock the renderer or send more pixels on the IPC router thread.
            source.queue(task!(walden_after_paint: move || {
                let Some(renderer) = renderer.upgrade() else { return };
                let Ok(mut renderer) = renderer.lock() else { return };
                if renderer.gate.painted(key) &&
                    let Some(next) = renderer.current_frame_holder.as_ref().map(FrameHolder::get_frame)
                {
                    renderer.render(next);
                }
            }));
        }).ok();
"""
ORIGINAL = """                    updates.push(ImageUpdate::UpdateImage(
                        current_frame.image_key,
                        descriptor,
                        SerializableImageData::Raw(GenericSharedMemory::from_arc_vec(
                            frame.get_data(),
                        )),
                        None,
                    ));"""
PACED = """                    let key = current_frame.image_key;
                    if let Some(reply) = &self.video_reply {
                        if self.gate.offer(key) {
                            updates.push(ImageUpdate::VideoFrame(
                                key, descriptor, GenericSharedMemory::from_arc_vec(frame.get_data()),
                                reply.clone(),
                            ));
                        }
                    } else {
                        // Fall back to the original path if the return channel failed.
                        updates.push(ImageUpdate::UpdateImage(
                            key, descriptor,
                            SerializableImageData::Raw(GenericSharedMemory::from_arc_vec(frame.get_data())),
                            None,
                        ));
                    }"""
SCRIPT_PATCH = {RENDERER: [
    ("#[derive(MallocSizeOf)]\npub(crate) struct MediaFrameRenderer {",
     GATE + """
#[derive(MallocSizeOf)]
pub(crate) struct MediaFrameRenderer {
    #[ignore_malloc_size_of = "only a copyable key and a bool"]
    gate: FrameGate<ImageKey>,
    video_reply: Option<GenericCallback<ImageKey>>,"""),
    ("            current_frame_holder: None,",
     """            current_frame_holder: None,
            gate: FrameGate::new(),
            video_reply: None,"""),
    ("        self.player_id = Some(player_id);",
     SETUP + "        self.player_id = Some(player_id);"),
    ("        self.current_frame_holder = None;",
     """        self.current_frame_holder = None;
        self.video_reply = None;
        self.gate = FrameGate::new();"""),
    ("        match &mut self.current_frame {",
     """        if frame.is_gl_texture() || self.current_frame.as_ref().is_none_or(|old|
            old.width != frame.get_width() || old.height != frame.get_height()
        ) {
            self.gate = FrameGate::new();
        }

        match &mut self.current_frame {"""),
    (ORIGINAL, PACED),
    ("        self.paint_api\n            .update_images(self.webview_id.into(), updates);",
     """        if !updates.is_empty() {
            self.paint_api.update_images(self.webview_id.into(), updates);
        }"""),
]}
