//! Editable text extraction from born-digital PDFs.

use hayro_interpret::font::{FontQuery, Glyph};
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask, interpret_page,
};
use kurbo::{Affine, Point, Rect};
use std::sync::Arc;

/// Encoded PDF input limit. The file reader checks this before allocating.
pub const MAX_FILE: usize = 32 * 1024 * 1024;
const MAX_PAGES: usize = 500;
const MAX_TEXT: usize = 1024 * 1024;

/// Read text in PDF content order, using glyph positions to infer lines and word spaces.
pub fn text(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > MAX_FILE {
        return Err("PDF-filen er større end 32 MB.".into());
    }
    // The dependency can panic on malformed content. Keep its failure within the importer.
    std::panic::catch_unwind(|| extract(bytes)).map_err(|_| "PDF-filen kunne ikke læses.".to_owned())?
}

fn extract(bytes: &[u8]) -> Result<String, String> {
    let pdf = hayro_syntax::Pdf::new(bytes.to_vec()).map_err(|_| "PDF-filen kunne ikke læses. Den kan være beskadiget eller beskyttet.")?;
    if pdf.pages().len() > MAX_PAGES {
        return Err("PDF-filen har mere end 500 sider.".into());
    }
    let mut device = Text::default();
    let settings = InterpreterSettings {
        font_resolver: Arc::new(|query| {
            let standard = match query {
                FontQuery::Standard(font) => *font,
                FontQuery::Fallback(font) => font.pick_standard_font(),
            };
            let (family, variant) = standard.postscript_name().split_once('-').unwrap_or((standard.postscript_name(), ""));
            let family = match family {
                "Courier" => "Courier New",
                "Helvetica" => "Arial",
                "Times" => "Times New Roman",
                other => other,
            };
            let style = match variant {
                "Bold" => "Bold",
                "Oblique" | "Italic" => "Italic",
                "BoldOblique" | "BoldItalic" => "Bold Italic",
                _ => "Regular",
            };
            let face = wordcraft_fonts::FontDb::global().face(family, style);
            Some((Arc::new(face.data().to_vec()), face.index()))
        }),
        ..InterpreterSettings::default()
    };
    for page in pdf.pages().iter() {
        let cache = InterpreterCache::new();
        let mut ctx = Context::new(Affine::IDENTITY, Rect::new(0.0, 0.0, 1.0, 1.0), &cache, pdf.xref(), settings.clone());
        device.previous = None;
        if !device.output.is_empty() {
            device.output.push('\n');
        }
        interpret_page(page, &mut ctx, &mut device);
        if device.full {
            return Err("PDF-filen indeholder for meget tekst til import.".into());
        }
    }
    if !device.readable {
        return Err("PDF-filen indeholder ingen læsbar tekst. Scannede sider kræver tekstgenkendelse (OCR).".into());
    }
    Ok(device.output)
}

#[derive(Default)]
struct Text {
    output: String,
    previous: Option<(Point, f64)>,
    readable: bool,
    full: bool,
}

impl Device<'_> for Text {
    fn draw_glyph(&mut self, glyph: &Glyph<'_>, ctm: Affine, transform: Affine, _: &Paint<'_>, mode: &GlyphDrawMode) {
        if self.full || matches!(mode, GlyphDrawMode::Stroke(_)) {
            return;
        }
        let transform = ctm * transform;
        let start = transform * Point::ORIGIN;
        // The interpreter's glyph transform takes coordinates in thousandths of an em.
        let size = (transform * Point::new(1000.0, 0.0)).distance(start);
        if !start.x.is_finite() || !start.y.is_finite() || !size.is_finite() || size == 0.0 {
            return;
        }
        let mapped = glyph.as_unicode();
        let mut char_buf = [0; 4];
        let text = match &mapped {
            Some(hayro_cmap::BfString::Char(c)) => c.encode_utf8(&mut char_buf),
            Some(hayro_cmap::BfString::String(s)) => s.as_str(),
            None => "\u{fffd}",
        };
        if self.output.len().saturating_add(text.len()).saturating_add(2) > MAX_TEXT {
            self.full = true;
            return;
        }
        if let Some((end, last_size)) = self.previous {
            let size = size.min(last_size);
            if (start.y - end.y).abs() > size * 0.45 || start.x < end.x - size {
                self.output.push('\n');
            } else if start.x - end.x > size * 0.24 && !self.output.ends_with(char::is_whitespace) && !text.starts_with(char::is_whitespace) {
                self.output.push(' ');
            }
        }
        self.output.extend(text.chars().filter(|c| !c.is_control()));
        self.readable |= mapped.is_some() && text.chars().any(|c| !c.is_whitespace() && !c.is_control());
        let advance = match glyph {
            Glyph::Outline(outline) => outline.advance_width().map_or(500.0, f64::from),
            Glyph::Type3(_) => 500.0,
        };
        self.previous = Some((transform * Point::new(advance, 0.0), size));
    }

    fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
    fn set_blend_mode(&mut self, _: BlendMode) {}
    fn draw_path(&mut self, _: &kurbo::BezPath, _: Affine, _: &Paint<'_>, _: &PathDrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
    fn draw_image(&mut self, _: Image<'_, '_>, _: Affine) {}
    fn pop_clip_path(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}
