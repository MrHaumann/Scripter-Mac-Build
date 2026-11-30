use super::{Element, install_styles};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};
use wordcraft_doc::{Document, props::LineSpacing};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElementFormat {
    pub font: String,
    pub size: f32,
    pub left: f32,
    pub right: f32,
    pub after: f32,
    pub line: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub width: f32,
    pub height: f32,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    pub elements: BTreeMap<String, ElementFormat>,
}
impl Preset {
    pub fn read(doc: &Document) -> Self {
        let page = &doc.last_section;
        let defaults = std::cell::OnceCell::new();
        let elements = Element::ALL
            .into_iter()
            .filter_map(|e| {
                let style = doc.styles.get(e.id()).or_else(|| defaults.get_or_init(super::blank_document).styles.get(e.id()))?;
                Some((
                    e.id().into(),
                    ElementFormat {
                        font: style.chr.font.clone().unwrap_or_else(|| "Courier New".into()),
                        size: style.chr.size.unwrap_or(12.),
                        left: style.para.indent_left.unwrap_or(0.),
                        right: style.para.indent_right.unwrap_or(0.),
                        after: style.para.space_after.unwrap_or(0.),
                        line: match style.para.line_spacing {
                            Some(LineSpacing::Exactly(v) | LineSpacing::AtLeast(v)) => v,
                            Some(LineSpacing::Multiple(n)) => n * 12.,
                            None => 12.,
                        },
                    },
                ))
            })
            .collect();
        Self {
            width: page.page_w,
            height: page.page_h,
            left: page.margin_left,
            right: page.margin_right,
            top: page.margin_top,
            bottom: page.margin_bottom,
            elements,
        }
    }
    pub fn valid(&self) -> bool {
        (100.0..=3000.).contains(&self.width)
            && (100.0..=3000.).contains(&self.height)
            && [self.left, self.right, self.top, self.bottom].iter().all(|n| (0.0..=1000.).contains(n))
            && self.left + self.right + 36. < self.width
            && self.top + self.bottom + 36. < self.height
            && self.elements.len() == Element::ALL.len()
            && self.elements.iter().all(|(id, e)| {
                Element::from_id(id).is_some()
                    && !e.font.trim().is_empty()
                    && e.font.len() <= 128
                    && (5.0..=96.).contains(&e.size)
                    && (5.0..=144.).contains(&e.line)
                    && (0.0..=144.).contains(&e.after)
                    && (0.0..=1000.).contains(&e.left)
                    && (0.0..=1000.).contains(&e.right)
                    && e.left + e.right + 24. < self.width - self.left - self.right
            })
    }
    pub fn apply(&self, doc: &mut Document) {
        install_styles(doc);
        self.apply_page(&mut doc.last_section);
        let cover = super::cover_len(doc);
        if cover > 0 {
            self.apply_page(doc.section_mut(0));
            if let Ok(title) = doc.para_mut(wordcraft_doc::StoryRef::Body, &wordcraft_doc::Path::top(0)) {
                title.props.space_before = Some((self.height / 3. - self.top).max(0.));
                title.touch();
            }
        }
        self.apply_elements(doc);
    }

    fn apply_page(&self, page: &mut wordcraft_doc::section::SectionProps) {
        page.page_w = self.width;
        page.page_h = self.height;
        page.margin_left = self.left;
        page.margin_right = self.right;
        page.margin_top = self.top;
        page.margin_bottom = self.bottom;
    }

    fn apply_elements(&self, doc: &mut Document) {
        let styles = Arc::make_mut(&mut doc.styles);
        for (id, e) in &self.elements {
            if let Some(mut st) = styles.get(id).cloned() {
                st.chr.font = Some(e.font.clone());
                st.chr.size = Some(e.size);
                st.para.indent_left = Some(e.left);
                st.para.indent_right = Some(e.right);
                st.para.space_after = Some(e.after);
                st.para.line_spacing = Some(LineSpacing::Exactly(e.line));
                styles.upsert(st)
            }
        }
    }
}
