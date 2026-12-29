"""Bound video uploads and keep hidden or closed views from accumulating frames.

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
    ("        transaction.generate_frame(0, true /* present */, false /* tracked */, reason);",
     """        // Walden does not call paint() on hidden surfaces. Publishing a new
        // scene for every background DOM change would queue unread documents.
        // Keep the scene updates. Showing a view rebuilds the root and requests
        // one frame with the current content, including floating video.
        if reason == RenderReasons::SCENE &&
            !self.webview_renderers.is_empty() &&
            self.webview_renderers.values().all(|view| view.hidden())
        {
            return;
        }
        transaction.generate_frame(0, true /* present */, false /* tracked */, reason);"""),
    ("use servo_base::generic_channel::{GenericReceiver, GenericSharedMemory};",
     "use servo_base::generic_channel::{GenericCallback, GenericSharedMemory};"),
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

# The renderer owns the primary callback. Carry one shared block through it
# instead of handing two child-created receivers to the renderer. On Windows
# a fragmented write to a moved receiver can outlive its originating tab.
API_PATCH["Cargo.toml"] = [
    ("[dependencies.raw-window-handle]",
     """[dependencies.postcard]
version = "=1.2.0"
default-features = false
features = ["use-std"]

[dependencies.raw-window-handle]"""),
]

OLD_TRANSFER = """        let (display_list_data_sender, display_list_data_receiver) =
            generic_channel::channel().unwrap();
        let (display_list_info_sender, display_list_info_receiver) =
            generic_channel::channel().unwrap();
        if let Err(e) = self.0.send(PaintMessage::SendDisplayList {
            webview_id,
            display_list_descriptor,
            display_list_info_receiver,
            display_list_data_receiver,
        }) {
            warn!("Error sending display list: {}", e);
        }

        if let Err(error) = display_list_info_sender.send(display_list_info.clone()) {
            warn!("Error sending display list info: {error}. Not sending the rest");
            return;
        }
        let display_list_data = SerializableDisplayListPayload {
            items_data: display_list_data.items_data,
            spatial_tree: display_list_data.spatial_tree,
        };

        if let Err(error) = display_list_data_sender.send(display_list_data) {
            warn!("Error sending display list: {error}");
        }"""

SHARED_TRANSFER = """        let payload = SerializableDisplayListPayload {
            items_data: display_list_data.items_data,
            spatial_tree: display_list_data.spatial_tree,
        };
        let Ok(bytes) = postcard::to_allocvec(&(display_list_info, payload)) else {
            return warn!("Could not encode display list");
        };
        if let Err(error) = self.0.send(PaintMessage::SendDisplayList {
            webview_id,
            display_list_descriptor,
            display_list: DisplayListBuffer(GenericSharedMemory::from_vec(bytes)),
        }) {
            warn!("Error sending display list: {error}");
        }"""

BUFFER = """/// Metadata and drawing commands held outside the main IPC message.
#[derive(Serialize, Deserialize)]
pub struct DisplayListBuffer(GenericSharedMemory);

impl DisplayListBuffer {
    /// Decode a local snapshot. An abandoned message needs no further reads.
    pub fn decode(self) -> Option<(PaintDisplayListInfo, SerializableDisplayListPayload)> {
        let bytes = self.0.into_arc_vec();
        let (list, trailing) = postcard::take_from_bytes(&bytes).ok()?;
        trailing.is_empty().then_some(list)
    }
}

"""

API_PATCH["lib.rs"].extend([
    ("GenericCallback, GenericReceiver, GenericSender,", "GenericCallback, GenericSender,"),
    ("""        /// A [`GenericReceiver`] used to send the [`PaintDisplayListInfo`].
        display_list_info_receiver: GenericReceiver<PaintDisplayListInfo>,
        /// A [`GenericReceiver`] used to send the serialized  version of `DisplayListPayload.
        display_list_data_receiver: GenericReceiver<SerializableDisplayListPayload>,""",
     """        /// One independently owned block for this update.
        display_list: DisplayListBuffer,"""),
    ("/// A serializable version of `DisplayListPayload`.",
     BUFFER + "/// A serializable version of `DisplayListPayload`."),
    ("""    /// We send the `PaintDisplayListInfo` and `DisplayListPayload` separately to not overwhelm
    /// the ipc_channel (see <https://github.com/servo/servo/pull/36484>)""",
     """    /// Keep the payload off the main IPC channel (servo/servo#36484).
    /// Only its shared memory reference travels with the descriptor."""),
    (OLD_TRANSFER, SHARED_TRANSFER),
])

PAINT_PATCH["paint.rs"] = [
    ("""                display_list_info_receiver,
                display_list_data_receiver,
            } => {
                if let Some(mut painter) = self.maybe_painter_mut(webview_id.into()) {
                    painter.handle_new_display_list(
                        webview_id,
                        display_list_descriptor,
                        display_list_info_receiver,
                        display_list_data_receiver,
                    );""",
     """                display_list,
            } => {
                if let Some(mut painter) = self.maybe_painter_mut(webview_id.into()) {
                    let Some((info, data)) = display_list.decode() else {
                        return warn!("Could not decode display list");
                    };
                    painter.handle_new_display_list(webview_id, display_list_descriptor, info, data);"""),
]

PAINT_PATCH["painter.rs"].append((
    """        display_list_info_receiver: GenericReceiver<PaintDisplayListInfo>,
        display_list_data_receiver: GenericReceiver<SerializableDisplayListPayload>,
    ) {
        let Ok(display_list_info) = display_list_info_receiver.recv() else {
            return log::error!("Could not receive display list info");
        };
        let Ok(display_list_data) = display_list_data_receiver.recv() else {
            return log::error!("Could not receive display list data");
        };""",
    """        display_list_info: PaintDisplayListInfo,
        display_list_data: SerializableDisplayListPayload,
    ) {""",
))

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
