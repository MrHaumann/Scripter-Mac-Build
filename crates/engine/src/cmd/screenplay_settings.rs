use super::{CmdError, CmdResult, Element, Session, Value, json, p};
use crate::Selection;
use std::sync::Arc;
use wordcraft_doc::props::{Align, CharProps, Rgb, TextColor};
use wordcraft_doc::styles::Style;
use wordcraft_doc::{Paragraph, Pos, para_block};

pub fn bold_speakers(s: &mut Session, v: &Value) -> CmdResult {
    let bold = p::bool(v, "value").ok_or_else(|| CmdError::Params("Angiv om talernavne skal vises med fed skrift".into()))?;
    let id = Element::Character.id();
    let styles = Arc::make_mut(&mut s.doc.styles);
    let style = styles.get_mut(id).ok_or_else(|| CmdError::Params("Manuskriptet mangler talertypografien".into()))?;
    style.chr.bold = Some(bold);
    style.chr.bold_cs = Some(bold);
    for block in &mut s.doc.body {
        if matches!(block.as_ref(), wordcraft_doc::Block::Para(para) if para.props.style.as_deref() == Some(id))
            && let wordcraft_doc::Block::Para(para) = Arc::make_mut(block)
        {
            let apply = |props: &mut CharProps| {
                props.bold = None;
                props.bold_cs = None;
                let resolved = styles.resolve_char(Some(id), props);
                if resolved.bold != bold {
                    props.bold = Some(bold);
                }
                if resolved.bold_cs != bold {
                    props.bold_cs = Some(bold);
                }
            };
            apply(&mut para.mark);
            for run in &mut para.runs {
                apply(&mut run.props);
            }
            para.touch();
        }
    }
    if super::current(s) == Some(Element::Character)
        && let Some(pending) = &mut s.pending
    {
        pending.bold = None;
        pending.bold_cs = None;
    }
    Ok(json!({"value":bold}))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CoverField {
    Title,
    Author,
    Version,
    Contact,
}

impl CoverField {
    pub(super) const ALL: [Self; 4] = [Self::Title, Self::Author, Self::Version, Self::Contact];

    fn key(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Author => "author",
            Self::Version => "version",
            Self::Contact => "contact",
        }
    }

    pub(super) fn style(self) -> &'static str {
        match self {
            Self::Title => "ScriptCovertitle",
            Self::Author => "ScriptCoverauthor",
            Self::Version => "ScriptCoverversion",
            Self::Contact => "ScriptCovercontact",
        }
    }

    pub(super) fn install(self, doc: &mut wordcraft_doc::Document) {
        let id = self.style();
        if doc.styles.get(id).is_none() {
            Arc::make_mut(&mut doc.styles).upsert(Style { id: id.into(), name: format!("Forside {}", self.key()), ..Default::default() });
        }
    }

    pub(super) fn format(self, para: &mut Paragraph, title_size: f32, top: f32, align: Align) {
        let (size, spacing, color) = match self {
            Self::Title => (title_size, top, Rgb(28, 73, 52)),
            Self::Author => (15., 21., Rgb(37, 48, 42)),
            Self::Version | Self::Contact => (12., 10., Rgb(77, 91, 83)),
        };
        para.props.style = Some(self.style().into());
        para.props.align = Some(align);
        para.props.space_before = Some(spacing);
        para.props.space_after = Some(0.);
        let format = |props: &mut CharProps| {
            props.font = Some("Courier New".into());
            props.size = Some(size);
            props.bold = (self == Self::Title).then_some(true);
            props.color = Some(TextColor::Rgb(color));
        };
        format(&mut para.mark);
        for run in &mut para.runs {
            format(&mut run.props);
        }
        para.touch();
    }
}

pub(super) fn cover_section(page: &wordcraft_doc::SectionProps) -> Box<wordcraft_doc::SectionProps> {
    let mut section = page.clone();
    section.headers = Default::default();
    section.footers = Default::default();
    section.title_page = false;
    section.page_num_start = None;
    Box::new(section)
}

pub fn cover(s: &mut Session, v: &Value) -> CmdResult {
    let fields = CoverField::ALL;
    let values = fields.map(|field| v.get(field.key()).and_then(Value::as_str).unwrap_or("").trim());
    if values.first().is_none_or(|v| v.is_empty()) || values.iter().any(|v| v.len() > 512 || v.contains(['\r', '\n'])) {
        return Err(CmdError::Params("Angiv titel og højst 512 tegn pr. felt".into()));
    }
    let title_size = v.get("size").and_then(Value::as_f64).unwrap_or(40.).clamp(12., 72.) as f32;
    let top = v.get("top").and_then(Value::as_f64).unwrap_or(33.).clamp(10., 65.) as f32;
    let align = match v.get("align").and_then(Value::as_str) {
        Some("left") => Align::Left,
        Some("right") => Align::Right,
        _ => Align::Center,
    };
    let num = crate::screenplay::cover_len(&s.doc);
    let mut cover = Vec::new();
    let top = (s.doc.last_section.page_h * top / 100. - s.doc.last_section.margin_top).max(0.);
    for (field, text) in fields.into_iter().zip(values) {
        if text.is_empty() {
            continue;
        }
        field.install(&mut s.doc);
        let mut p = Paragraph::with_text(text, CharProps::default());
        field.format(&mut p, title_size, top, align);
        cover.push(p)
    }
    if let Some(last) = cover.last_mut() {
        last.section = Some(cover_section(&s.doc.last_section));
    }
    let next = cover.len();
    s.doc.body.splice(..num, cover.into_iter().map(para_block));
    s.doc.last_section.page_num_start = Some(1);
    if s.doc.body.len() == next {
        s.doc.body.push(para_block(Paragraph::new().styled(Element::Scene.id())))
    }
    s.doc.core.title = values.first().copied().unwrap_or_default().into();
    s.doc.core.creator = values.get(1).copied().unwrap_or_default().into();
    s.sel = Selection::caret(Pos::body(next, 0));
    Ok(json!({"fields":next}))
}

pub fn preset(s: &mut Session, v: &Value) -> CmdResult {
    let preset: crate::screenplay::Preset = if let Some(name) = p::str(v, "load") {
        s.prefs.screenplay_presets.get(name).cloned().ok_or_else(|| CmdError::Params("Ukendt preset".into()))?
    } else {
        serde_json::from_value(v.get("format").cloned().unwrap_or_default()).map_err(|_| CmdError::Params("Ugyldigt format".into()))?
    };
    if !preset.valid() {
        return Err(CmdError::Params("Kontrollér sidens mål, skrift og indryk".into()));
    }
    if let Some(name) = v.get("saveAs").and_then(Value::as_str) {
        let name = name.trim();
        if name.is_empty() || name.len() > 96 || (s.prefs.screenplay_presets.len() >= 64 && !s.prefs.screenplay_presets.contains_key(name)) {
            return Err(CmdError::Params("Ugyldigt presetnavn eller for mange presets".into()));
        }
        s.prefs.screenplay_presets.insert(name.into(), preset);
    } else {
        preset.apply(&mut s.doc)
    }
    Ok(json!({}))
}

pub fn remember(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?.trim().to_uppercase();
    if name.is_empty()
        || name.len() > 256
        || (s.prefs.screenplay_names.len() >= 16_384 && !s.prefs.screenplay_names.contains(&name))
        || !crate::screenplay::speakers(&s.doc).contains(&name)
    {
        return Err(CmdError::Params("Vælg en taler med en replik".into()));
    }
    s.prefs.screenplay_names.insert(name);
    Ok(json!({}))
}
