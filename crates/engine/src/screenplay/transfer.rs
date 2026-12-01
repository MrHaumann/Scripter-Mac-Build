//! Keep screenplay layout in other editors, including when Word pastes into a document
//! whose styles differ. Scripter uses the named styles for editing.

use std::sync::Arc;

use wordcraft_doc::edit::Fragment;
use wordcraft_doc::props::{CharProps, ParaProps};
use wordcraft_doc::styles::StyleSheet;
use wordcraft_doc::{Block, Document, Paragraph};

use super::Element;

const DOCX_FORMAT: &str = "ScripterSourceFormatting";

fn style_of(para: &Paragraph) -> Option<&str> {
    para.props.style.as_deref().filter(|id| {
        Element::from_id(id).is_some() || matches!(*id, "ScriptCovertitle" | "ScriptCoverauthor" | "ScriptCoverversion" | "ScriptCovercontact")
    })
}

/// Apply a style value directly for transfer, or give it back to the style on reopen.
/// In particular, Word edits that differ from the style remain direct formatting.
fn sync<T: PartialEq>(field: &mut Option<T>, value: T, reopen: bool) {
    if reopen {
        field.take_if(|direct| *direct == value);
    } else {
        field.get_or_insert(value);
    }
}

fn characters(styles: &StyleSheet, id: &str, props: &mut CharProps, reopen: bool) {
    let inherited = styles.resolve_char(Some(id), &CharProps { style: props.style.clone(), ..Default::default() });
    sync(&mut props.font, inherited.font, reopen);
    sync(&mut props.size, inherited.size, reopen);
    sync(&mut props.bold, inherited.bold, reopen);
    sync(&mut props.italic, inherited.italic, reopen);
    sync(&mut props.caps, inherited.caps, reopen);
}

fn apply(styles: &StyleSheet, para: &mut Paragraph, reopen: bool) {
    let Some(id) = style_of(para).map(str::to_owned) else { return };
    let inherited = styles.resolve_para(&ParaProps { style: Some(id.clone()), ..Default::default() });
    let p = &mut para.props;
    sync(&mut p.align, inherited.align, reopen);
    sync(&mut p.indent_left, inherited.indent_left, reopen);
    sync(&mut p.indent_right, inherited.indent_right, reopen);
    sync(&mut p.indent_first, inherited.indent_first, reopen);
    sync(&mut p.space_before, inherited.space_before, reopen);
    sync(&mut p.space_after, inherited.space_after, reopen);
    sync(&mut p.line_spacing, inherited.line_spacing, reopen);
    sync(&mut p.keep_next, inherited.keep_next, reopen);
    sync(&mut p.keep_lines, inherited.keep_lines, reopen);
    sync(&mut p.widow_control, inherited.widow_control, reopen);
    sync(&mut p.contextual_spacing, inherited.contextual_spacing, reopen);
    characters(styles, &id, &mut para.mark, reopen);
    for run in &mut para.runs {
        characters(styles, &id, &mut run.props, reopen);
    }
    para.touch();
}

fn format_body(doc: &mut Document, styles: &StyleSheet, reopen: bool) {
    for block in &mut doc.body {
        if matches!(block.as_ref(), Block::Para(para) if style_of(para).is_some())
            && let Block::Para(para) = Arc::make_mut(block)
        {
            apply(styles, para, reopen);
        }
    }
}

pub(crate) fn for_docx(doc: &Document) -> Option<Document> {
    if !doc.body.iter().any(|block| matches!(block.as_ref(), Block::Para(para) if style_of(para).is_some())) {
        return None;
    }
    let mut formatted = doc.clone();
    format_body(&mut formatted, &doc.styles, false);
    formatted.set_custom_prop(DOCX_FORMAT, "1");
    Some(formatted)
}

pub(crate) fn reopen(doc: &mut Document) {
    if doc.custom_prop(DOCX_FORMAT) == Some("1") {
        doc.remove_custom_prop(DOCX_FORMAT);
        let styles = doc.styles.clone();
        format_body(doc, &styles, true);
    }
}

/// Spell the visible uppercase forms out in the clipboard text. HTML and RTF consumers
/// can then use that spelling even if they omit caps formatting on paste.
fn visible_case(para: &mut Paragraph) {
    if !para.runs.iter().any(|run| run.props.caps == Some(true)) {
        return;
    }
    let mut text = String::with_capacity(para.text.len());
    let mut lengths = Vec::with_capacity(para.runs.len());
    for (range, props) in para.run_ranges() {
        let Some(run_text) = para.text.get(range) else { return };
        let start = text.len();
        if props.caps == Some(true) {
            text.extend(run_text.chars().flat_map(char::to_uppercase));
        } else {
            text.push_str(run_text);
        }
        lengths.push(text.len() - start);
    }
    for (run, len) in para.runs.iter_mut().zip(lengths) {
        run.len = len;
    }
    para.text = text;
}

pub(crate) fn for_clipboard(fragment: &Fragment, source: &Document) -> Option<Document> {
    if !fragment.blocks.iter().any(|block| matches!(block, Block::Para(para) if style_of(para).is_some())) {
        return None;
    }
    let mut doc = fragment.to_document();
    doc.last_section = source.last_section.clone();
    let mut after_cover = false;
    for block in &mut doc.body {
        let Block::Para(para) = Arc::make_mut(block) else { continue };
        if after_cover {
            para.props.page_break_before = Some(true);
        }
        after_cover = false;
        if let Some(id) = style_of(para) {
            // A clipboard page break keeps the cover separate without changing the
            // recipient document's sections or headers.
            if Element::from_id(id).is_none() {
                after_cover = para.section.take().is_some();
            }
            apply(&source.styles, para, false);
            visible_case(para);
        }
    }
    Some(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use serde_json::json;
    use wordcraft_doc::Pos;
    use wordcraft_doc::props::{Align, LineSpacing};

    fn manuscript() -> Session {
        let mut doc = super::super::blank_document();
        doc.body = [
            (Element::Scene, "Ext. Skov – nat"),
            (Element::Action, "Bjørk venter."),
            (Element::Character, "Bjørk"),
            (Element::Parenthetical, "(hvisker)"),
            (Element::Dialogue, "Er du der?"),
        ]
        .into_iter()
        .map(|(e, text)| wordcraft_doc::para_block(Paragraph::with_text(text, CharProps::default()).styled(e.id())))
        .collect();
        let mut s = Session::new(doc);
        s.run("script.cover", &json!({"title":"Testmanuskript","author":"Testforfatter"})).unwrap();
        s.run("script.boldSpeakers", &json!({"value":true})).unwrap();
        s
    }

    #[test]
    fn copy_exports_screenplay_styles_as_editable_html_and_rtf() {
        let mut s = manuscript();
        s.run("select.all", &json!({})).unwrap();
        let copy = s.run("edit.copy", &json!({})).unwrap();
        let html = copy["html"].as_str().unwrap();
        let rtf = copy["rtf"].as_str().unwrap();
        assert!(html.contains("margin-left:155.9pt") && html.contains("margin-right:70.87pt"), "{html}");
        assert!(html.contains("margin-bottom:12pt") && html.contains("line-height:12pt"), "{html}");
        assert!(html.contains("font-family:'Courier New'") && html.contains("<strong>"), "{html}");
        assert!(html.contains("text-align:center") && html.contains("page-break-before:always"), "{html}");
        assert!(html.contains("BJØRK") && html.contains("Bjørk venter."), "{html}");
        assert!(rtf.contains(r"\li3118") && rtf.contains(r"\ri1417") && rtf.contains(r"\sl-240\slmult0"), "{rtf}");
        assert!(rtf.contains(r"\pagebb") && rtf.contains(r"\keepn"), "{rtf}");
        let pasted = wordcraft_formats::rtf::import(rtf.as_bytes()).unwrap();
        let cue = pasted.para_at(&Pos::body(4, 0)).unwrap();
        assert_eq!(cue.text, "BJØRK");
        assert_eq!(cue.props.indent_left, Some(155.9));
        assert_eq!(cue.props.line_spacing, Some(LineSpacing::Exactly(12.)));
        assert_eq!(cue.props_of_char(0).bold, Some(true));
    }

    #[test]
    fn long_manuscript_keeps_editable_word_format_and_exports_a4_pdf() {
        let mut s = manuscript();
        let start = super::super::cover_len(&s.doc);
        let sample = s.doc.body[start..].to_vec();
        for index in 2..=36 {
            for (offset, template) in sample.iter().enumerate() {
                let mut block = template.clone();
                if offset == 0
                    && let Block::Para(para) = std::sync::Arc::make_mut(&mut block)
                {
                    para.insert_text(para.len(), &format!(" · {index}"), &CharProps::default()).unwrap();
                }
                s.doc.body.push(block);
            }
        }
        let docx = crate::io::save_bytes("aflevering.docx", &s.doc).unwrap();
        let word = wordcraft_docx::read(&docx).unwrap();
        let last = word.para_at(&Pos::body(word.body.len() - 3, 0)).unwrap();
        assert_eq!(last.text, "Bjørk");
        assert_eq!(last.props.indent_left, Some(155.9));
        assert_eq!(last.props_of_char(0).bold, Some(true));

        let reopened = crate::io::open_bytes("aflevering.docx", &docx).unwrap();
        assert_eq!(super::super::scene_starts(&reopened).count(), 36);
        let mut reopened = Session::new(reopened);
        let layout = reopened.export_layout();
        assert!(layout.pages.len() > 5);
        assert!(layout.pages.iter().all(|page| (page.w - 595.28).abs() < 0.1 && (page.h - 841.89).abs() < 0.1));
        let (pdf, plan) = reopened.print_pdf(&json!({})).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert_eq!(plan.pages.len(), layout.pages.len());

        reopened.run("select.all", &json!({})).unwrap();
        let copy = reopened.run("edit.copy", &json!({})).unwrap();
        let rtf = copy["rtf"].as_str().unwrap();
        let pasted = wordcraft_formats::rtf::import(rtf.as_bytes()).unwrap();
        let cue = pasted.para_at(&Pos::body(pasted.body.len() - 3, 0)).unwrap();
        assert_eq!(cue.text, "BJØRK");
        assert_eq!(cue.props.indent_left, Some(155.9));
        assert_eq!(cue.props.line_spacing, Some(LineSpacing::Exactly(12.)));
        assert_eq!(cue.props_of_char(0).bold, Some(true));
    }

    #[test]
    fn word_file_carries_layout_directly_and_reopened_manuscript_can_change_presets() {
        let mut s = manuscript();
        let dialogue = Pos::body(6, 0);
        s.doc.para_mut(dialogue.story, &dialogue.path).unwrap().props.space_after = Some(18.);
        let word_file = crate::io::save_bytes("test.docx", &s.doc).unwrap();
        let word_model = wordcraft_docx::read(&word_file).unwrap();
        let cue_pos = Pos::body(4, 0);
        let cue = word_model.para_at(&cue_pos).unwrap();
        assert_eq!(cue.props.style.as_deref(), Some(Element::Character.id()));
        assert_eq!(cue.props.indent_left, Some(155.9));
        assert_eq!(cue.props.space_after, Some(0.));
        assert_eq!(cue.props.align, Some(Align::Left));
        assert_eq!(cue.props.line_spacing, Some(LineSpacing::Exactly(12.)));
        assert_eq!(cue.props_of_char(0).font.as_deref(), Some("Courier New"));
        assert_eq!(cue.props_of_char(0).bold, Some(true));
        assert_eq!(cue.props_of_char(0).caps, Some(true));
        assert!(word_model.para_at(&Pos::body(1, 0)).unwrap().section.is_some());

        let mut doc = crate::io::open_bytes("test.docx", &word_file).unwrap();
        let cue = doc.para_at(&cue_pos).unwrap();
        assert_eq!(cue.props.indent_left, None);
        assert_eq!(cue.props_of_char(0).bold, None);
        assert_eq!(doc.para_at(&dialogue).unwrap().props.space_after, Some(18.));
        let mut preset = super::super::Preset::read(&doc);
        preset.elements.get_mut(Element::Character.id()).unwrap().left = 100.;
        preset.apply(&mut doc);
        assert_eq!(doc.styles.resolve_para(&doc.para_at(&cue_pos).unwrap().props).indent_left, 100.);
    }
}
