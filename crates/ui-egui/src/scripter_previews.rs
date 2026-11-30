//! Start-screen thumbnails. Render saved documents outside the UI thread, one at a time.

use egui::{Align2, ColorImage, Context, Id, Rect, Sense, TextureHandle, Ui, pos2, vec2};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};

use crate::theme::{Tokens, regular, semibold};

type PreviewResult = (String, Option<ColorImage>);

#[derive(Clone, Default)]
pub(super) struct Previews {
    images: HashMap<String, Option<TextureHandle>>,
    pending: Option<Arc<Mutex<mpsc::Receiver<PreviewResult>>>>,
}

fn cache_id(ctx: &Context) -> Id {
    Id::unique(("scripter_delivered_previews", ctx.viewport_id()))
}

pub(super) fn take(ctx: &Context) -> Previews {
    let id = cache_id(ctx);
    ctx.data_mut(|data| data.remove_temp(id)).unwrap_or_default()
}

pub(super) fn keep(ctx: &Context, previews: Previews) {
    let id = cache_id(ctx);
    ctx.data_mut(|data| data.insert_temp(id, previews));
}

impl Previews {
    fn texture(&mut self, ctx: &Context, path: &str) -> Option<&TextureHandle> {
        if let Some(waiting) = &self.pending {
            let result = waiting.lock().ok().map(|receiver| receiver.try_recv());
            match result {
                Some(Ok((finished_path, image))) => {
                    let texture = image.map(|image| ctx.load_texture("Manuskriptpreview", image, egui::TextureOptions::LINEAR));
                    self.images.insert(finished_path, texture);
                    self.pending = None;
                }
                Some(Err(mpsc::TryRecvError::Empty)) => {}
                _ => self.pending = None,
            }
        }
        if self.pending.is_none() && !self.images.contains_key(path) {
            self.request(ctx, path);
        }
        self.images.get(path).and_then(Option::as_ref)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn request(&mut self, ctx: &Context, path: &str) {
        let (send, receive) = mpsc::sync_channel(1);
        let filename = path.to_owned();
        let ctx = ctx.clone();
        let view = ctx.viewport_id();
        let worker = std::thread::Builder::new().name("manuscript-preview".into()).spawn(move || {
            let image = thumbnail(std::path::Path::new(&filename));
            let _ = send.send((filename, image));
            ctx.request_repaint_of(view);
        });
        if worker.is_ok() {
            self.pending = Some(Arc::new(Mutex::new(receive)));
        } else {
            self.images.insert(path.to_owned(), None);
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn request(&mut self, _: &Context, path: &str) {
        self.images.insert(path.to_owned(), None);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn thumbnail(path: &std::path::Path) -> Option<ColorImage> {
    // Opening from a card still works for files outside the thumbnail budget.
    if std::fs::metadata(path).ok()?.len() > 24 * 1024 * 1024 {
        return None;
    }
    let document = wordcraft_engine::io::open_path(path).ok()?;
    let session = wordcraft_engine::Session::new(document);
    let layout = session.export_layout();
    let page = layout.pages.first()?;
    let scale = 240. / page.w.max(page.h).max(1.);
    let image = wordcraft_render::render_page(&session.doc, page, scale, &crate::canvas::screen_render_options());
    Some(ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.to_straight()))
}

pub(super) fn card(ui: &mut Ui, previews: &mut Previews, path: &str, title: &str, date: Option<&str>, width: f32, index: usize) -> bool {
    let t = Tokens::get(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(width, 193.), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), title));
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let paint = ui.painter_at(rect.expand(2.));
    paint.rect_filled(rect.translate(vec2(0., 2.)), 11., t.page_shadow);
    paint.rect_filled(rect, 11., if response.hovered() { t.hover } else { t.panel });
    let border = if response.hovered() || response.has_focus() { t.accent } else { t.border };
    paint.rect_stroke(rect, 11., egui::Stroke::new(1., border), egui::StrokeKind::Inside);
    let well = Rect::from_min_max(rect.min + vec2(8., 8.), pos2(rect.right() - 8., rect.top() + 138.));
    paint.rect_filled(well, 7., t.canvas);
    if let Some(texture) = previews.texture(ui.ctx(), path) {
        let size = texture.size_vec2();
        let scale = (114. / size.y).min((well.width() - 10.) / size.x);
        let paper = Rect::from_center_size(well.center(), size * scale);
        paint.rect_filled(paper.translate(vec2(1., 2.)), 2., t.page_shadow);
        paint.image(texture.id(), paper, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), egui::Color32::WHITE);
    } else {
        crate::icons::paint(&paint, Rect::from_center_size(well.center(), vec2(32., 32.)), "coverPage", t.text_dim, t.accent);
    }
    let name = paint.layout(title.to_owned(), semibold(13.), t.text, width - 22.);
    let name_area = Rect::from_min_max(rect.min + vec2(11., 145.), pos2(rect.right() - 11., rect.top() + 164.));
    paint.with_clip_rect(name_area).galley(name_area.min, name, t.text);
    if let Some(caption) = date.or((index == 0).then_some("Senest åbnet")) {
        paint.text(rect.min + vec2(11., 172.), Align2::LEFT_TOP, caption, regular(11.), t.text_dim);
    }
    response.on_hover_text(path).clicked()
}
