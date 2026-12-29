//! Névoa. All coordinates are logical points. The two vector sheets are
//! rasterized during the build, the background is decoded once on launch.
use crate::model::{board::Brush, visual};
use egui::{
    Align2, Color32 as Color, FontFamily, FontId, Image, Pos2, Rect, Response, Sense, StrokeKind,
    TextureHandle, TextureOptions, Ui, pos2, vec2,
};

include!(concat!(env!("OUT_DIR"), "/icons.rs"));
pub const FG: Color = Color::from_rgb(25, 47, 67);
pub const BASE: Color = Color::from_rgb(238, 243, 246);
pub const MUTED: Color = Color::from_rgb(52, 79, 100);
pub const DIM: Color = Color::from_rgb(80, 101, 121);
pub const ACCENT: Color = Color::from_rgb(37, 100, 130);
pub const PANEL: Color = Color::from_rgb(251, 253, 254);
pub const LINE: Color = Color::from_rgb(205, 217, 225);

pub fn bounds(r: visual::Bounds) -> Rect {
    area(r.x, r.y, r.w, r.h)
}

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

pub fn focus_ring(ui: &Ui, rect: Rect, radius: u8) {
    let ring = &visual::nevoa().focus;
    let painter = ui.painter();
    painter.rect_stroke(
        rect.expand(ring.halo_width),
        radius,
        (ring.halo_width, ink(ring.halo)),
        StrokeKind::Inside,
    );
    painter.rect_stroke(
        rect,
        radius,
        (ring.width, ink(ring.ink)),
        StrokeKind::Inside,
    );
}

// Reusable palette entries are shared with the panels. Other brushes arrive as RGBA.
pub fn ink(value: u32) -> Color {
    const PALETTE: [Color; 8] = [
        Color::TRANSPARENT,
        FG,
        BASE,
        MUTED,
        DIM,
        ACCENT,
        PANEL,
        LINE,
    ];
    PALETTE.get(value as usize).copied().unwrap_or_else(|| {
        let [r, g, b, a] = value.to_be_bytes();
        Color::from_rgba_unmultiplied(r, g, b, a)
    })
}

pub fn feedback(ui: &Ui, hit: &Response, style: &visual::Style, brush: Brush) -> Color {
    let background = if hit.hovered() {
        brush.hover
    } else {
        brush.fill
    };
    if background != 0 {
        fill(ui, hit.rect, style.radius as u8, ink(background));
    }
    ink(brush.ink)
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
        let theme = visual::nevoa();
        ctx.global_style_mut(|s| {
            s.animation_time = theme.transition;
            s.visuals.override_text_color = Some(FG);
            s.visuals.selection.bg_fill = ink(theme.selection);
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

    pub fn wordmark(&self, ui: &Ui, center: Pos2, sz: f32, name: &str, color: Color) {
        let style = visual::nevoa().wordmark;
        let mut job = egui::text::LayoutJob::default();
        job.append(
            name,
            0.,
            egui::TextFormat {
                font_id: FontId::new(sz, self.serif.clone()),
                color,
                extra_letter_spacing: sz * style.tracking,
                ..Default::default()
            },
        );
        let texture = ui.painter().layout_job(job);
        let mark = sz * style.logo;
        let gap = sz * style.gap;
        let left = center.x - (texture.size().x + mark + gap) / 2.;
        self.icon(
            ui,
            "W",
            pos2(left + mark / 2., center.y - mark * style.logo_lift),
            mark,
            color,
        );
        ui.painter().galley(
            pos2(
                left + mark + gap,
                center.y - texture.size().y / 2. - sz * style.type_lift,
            ),
            texture,
            color,
        );
    }

    pub fn backdrop(&self, ui: &Ui, r: Rect, corner: u8) {
        if !r.is_positive() {
            return;
        }
        let src = self.backdrop.resolution_vec2();
        let scale = (r.width() / src.x).max(r.height() / src.y);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), r.size() / (src * scale));
        Image::new(&self.backdrop)
            .uv(uv)
            .corner_radius(corner)
            .paint_at(ui, r);
    }

    pub(crate) fn row_content(
        &self,
        ui: &Ui,
        r: Rect,
        icon: &str,
        text: &str,
        color: Color,
        theme: &visual::Theme,
    ) {
        let style = &theme.row;
        self.icon(
            ui,
            icon,
            pos2(r.left() + theme.row_icon_x, r.center().y),
            style.icon_size,
            color,
        );
        if r.width() > theme.row_min_width {
            line(
                ui,
                r.shrink2(vec2(0., 1.))
                    .with_min_x(r.left() + theme.row_label_x),
                text,
                style.font_size,
                color,
            )
        }
    }
}
