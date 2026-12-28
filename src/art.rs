//! Névoa. All coordinates are logical points. The two vector sheets are
//! rasterized during the build, the background is decoded once on launch.
use egui::{
    Align2, Color32 as Color, FontFamily, FontId, Image, Pos2, Rect, Response, Sense, StrokeKind,
    TextureHandle, TextureOptions, Ui, pos2, vec2,
};

include!(concat!(env!("OUT_DIR"), "/icons.rs"));
pub const BG: Color = Color::from_rgb(228, 234, 237);
pub const FG: Color = Color::from_rgb(25, 47, 67);
pub const INK: Color = Color::from_rgb(29, 56, 73);
pub const BASE: Color = Color::from_rgb(238, 243, 246);
pub const MUTED: Color = Color::from_rgb(52, 79, 100);
pub const DIM: Color = Color::from_rgb(80, 101, 121);
pub const ACCENT: Color = Color::from_rgb(37, 100, 130);
pub const HOVER: Color = Color::from_rgb(213, 224, 230);
pub const PANEL: Color = Color::from_rgb(251, 253, 254);
pub const LINE: Color = Color::from_rgb(205, 217, 225);
pub const WHITE: Color = Color::WHITE;
pub const FADED: Color = Color::from_rgb(155, 173, 186);

pub fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}
pub fn fill(ui: &Ui, r: Rect, radius: u8, color: Color) {
    ui.painter().rect_filled(r, radius, color);
}
pub fn edge(ui: &Ui, r: Rect, radius: u8, color: Color) {
    ui.painter()
        .rect_stroke(r, radius, (1., color), StrokeKind::Inside);
}
pub fn label(ui: &Ui, p: Pos2, align: Align2, text: impl ToString, sz: f32, col: Color) {
    ui.painter()
        .text(p, align, text, FontId::proportional(sz), col);
}
pub fn line(ui: &Ui, r: Rect, s: &str, size: f32, col: Color) {
    let mut job = egui::text::LayoutJob::simple_singleline(
        s.replace(['\n', '\r'], " "),
        FontId::proportional(size),
        col,
    );
    job.wrap.max_width = r.width();
    job.wrap.max_rows = 1;
    let layout = ui.painter().layout_job(job);
    ui.painter()
        .with_clip_rect(r.intersect(ui.clip_rect()))
        .galley(
            pos2(r.left(), r.center().y - layout.size().y / 2.),
            layout,
            col,
        );
}
pub fn tap(ui: &Ui, id: impl egui::AsIdSalt, r: Rect) -> Response {
    ui.interact(r, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}
pub fn shadow(ui: &Ui, r: Rect, radius: u8) {
    for spread in (1..=8).rev() {
        let n = spread as f32;
        fill(
            ui,
            r.translate(vec2(0., n * 0.8)).expand(n),
            radius + spread,
            Color::from_rgba_unmultiplied(41, 80, 110, 3),
        );
    }
}

pub struct Art {
    pub backdrop: TextureHandle,
    logo: TextureHandle,
    glyphs: TextureHandle,
    serif: FontFamily,
}

impl Art {
    pub fn load(ctx: &egui::Context) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        let path = std::path::PathBuf::from(
            std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
        )
        .join("Fonts");
        let mut serif = FontFamily::Proportional;
        for (name, file) in [
            ("Segoe", "segoeui.ttf"),
            ("Baskerville", "BASKVILL.TTF"),
            ("Georgia", "georgia.ttf"),
        ] {
            if name == "Georgia" && serif != FontFamily::Proportional {
                continue;
            }
            if let Ok(bytes) = std::fs::read(path.join(file)) {
                fonts
                    .font_data
                    .insert(name.into(), egui::FontData::from_owned(bytes).into());
                if name == "Segoe" {
                    fonts
                        .families
                        .get_mut(&FontFamily::Proportional)
                        .unwrap()
                        .insert(0, name.into());
                } else {
                    serif = FontFamily::Name(name.into());
                    fonts.families.insert(serif.clone(), vec![name.into()]);
                }
            }
        }
        ctx.set_fonts(fonts);
        ctx.set_visuals(egui::Visuals::light());
        ctx.global_style_mut(|s| {
            s.animation_time = 0.1;
            s.visuals.override_text_color = Some(FG);
            s.visuals.selection.bg_fill = Color::from_rgb(179, 214, 230);
            s.visuals.selection.stroke.color = FG;
        });
        let image = image::load_from_memory_with_format(
            include_bytes!("../assets/nevoa.webp"),
            image::ImageFormat::WebP,
        )
        .unwrap()
        .to_rgb8();
        let backdrop = ctx.load_texture(
            "Névoa",
            egui::ColorImage::from_rgb(
                [image.width() as usize, image.height() as usize],
                image.as_raw(),
            ),
            TextureOptions::LINEAR,
        );
        let tex = |name, size, data: &[u8]| {
            ctx.load_texture(
                name,
                egui::ColorImage::from_rgba_premultiplied(size, data),
                TextureOptions::LINEAR,
            )
        };
        let logo = tex(
            "Walden",
            [144, 138],
            include_bytes!(concat!(env!("OUT_DIR"), "/walden.rgba")),
        );
        // Pack in two rows to stay below the 2048 px baseline before the first GL frame.
        let source = include_bytes!(concat!(env!("OUT_DIR"), "/icons.rgba"));
        let row = GLYPHS.len() / 2 * 72 * 4;
        let mut packed = Vec::with_capacity(source.len());
        for half in 0..2 {
            for pixels in source.chunks_exact(2 * row) {
                packed.extend_from_slice(&pixels[half * row..(half + 1) * row]);
            }
        }
        let glyphs = tex("Ícones", [GLYPHS.len() / 2 * 72, 144], &packed);
        Self {
            backdrop,
            logo,
            glyphs,
            serif,
        }
    }

    pub fn icon(&self, ui: &Ui, name: &str, center: Pos2, size: f32, col: Color) {
        let r = Rect::from_center_size(center, vec2(size, size));
        if name == "W" {
            ui.painter()
                .image(self.logo.id(), r, area(0., 0., 1., 1.), col);
            return;
        }
        let i = GLYPHS.iter().position(|x| *x == name).unwrap_or(0);
        let columns = GLYPHS.len() / 2;
        let n = columns as f32;
        ui.painter().image(
            self.glyphs.id(),
            r,
            area(
                (i % columns) as f32 / n,
                (i / columns) as f32 / 2.,
                1. / n,
                0.5,
            ),
            col,
        );
    }

    pub fn wordmark(&self, ui: &Ui, center: Pos2, sz: f32) {
        let mut job = egui::text::LayoutJob::default();
        job.append(
            "Walden",
            0.,
            egui::TextFormat {
                font_id: FontId::new(sz, self.serif.clone()),
                color: INK,
                extra_letter_spacing: -sz * 0.056,
                ..Default::default()
            },
        );
        let texture = ui.painter().layout_job(job);
        let mark = sz * 0.88;
        let gap = sz * 0.16;
        let left = center.x - (texture.size().x + mark + gap) / 2.;
        self.icon(
            ui,
            "W",
            pos2(left + mark / 2., center.y - mark * 0.015),
            mark,
            INK,
        );
        ui.painter().galley(
            pos2(
                left + mark + gap,
                center.y - texture.size().y / 2. - sz * 0.045,
            ),
            texture,
            INK,
        );
    }

    pub fn backdrop(&self, ui: &Ui, r: Rect, corner: u8) {
        let src = self.backdrop.resolution_vec2();
        let scale = (r.width() / src.x).max(r.height() / src.y);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), r.size() / (src * scale));
        Image::new(&self.backdrop)
            .uv(uv)
            .corner_radius(corner)
            .paint_at(ui, r);
    }

    pub fn tool(
        &self,
        ui: &Ui,
        r: Rect,
        name: &str,
        tip: &str,
        active: bool,
        enabled: bool,
    ) -> bool {
        let response = tap(ui, (name, tip, r.left() as i32, r.top() as i32), r);
        if enabled && (response.hovered() || active) {
            fill(ui, r, 10, HOVER)
        }
        let color = if !enabled {
            FADED
        } else if active {
            ACCENT
        } else {
            MUTED
        };
        self.icon(ui, name, r.center(), 17., color);
        enabled && response.on_hover_text(tip).clicked()
    }

    pub fn row(&self, ui: &Ui, r: Rect, key: &str, icon: &str, text: &str, active: bool) -> bool {
        let response = tap(ui, (key, r.top() as i32), r);
        if response.hovered() || active {
            fill(ui, r, 9, if active { BASE } else { HOVER })
        }
        let color = if active { ACCENT } else { MUTED };
        self.icon(ui, icon, pos2(r.left() + 16., r.center().y), 17., color);
        if r.width() > 44. {
            line(
                ui,
                r.shrink2(vec2(0., 1.)).with_min_x(r.left() + 34.),
                text,
                14.,
                color,
            )
        }
        response.on_hover_text(text).clicked()
    }
}
