//! Manuscript formatting goes through the command registry, including keyboard cycling.

#[path = "screenplay_input.rs"]
mod input;
pub(crate) use input::{empty_cue, finish_line, recognize_location, style_at};
use serde_json::{Value, json};

use crate::screenplay::{Element, install_styles};
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

#[path = "screenplay_settings.rs"]
mod settings;

pub fn current(s: &Session) -> Option<Element> {
    let para = s.doc.para_at(&s.sel.focus)?;
    Element::from_id(para.props.style.as_deref()?)
}

fn body_only(s: &Session) -> Option<&'static str> {
    if s.sel.focus.story != wordcraft_doc::StoryRef::Body || s.sel.focus.path.cell().is_some() {
        Some("screenplay elements belong to the main manuscript, outside tables")
    } else {
        None
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("script.completeScene", "Fuldfør sceneoverskrift", "Manuskript", input::complete_scene)
            .params(r#"{"heading": string, "advance"?: boolean}"#).when(body_only),
        CommandSpec::new("script.keepAction", "Fortsæt handling", "Manuskript", input::keep_action).when(body_only),
        CommandSpec::new("script.acceptCue", "Vælg taler", "Manuskript", input::accept_cue).params(r#"{"name": string}"#).when(body_only),
        CommandSpec::new("script.cover", "Rediger forside", "Manuskript", settings::cover)
            .params(r#"{"title": string, "author"?: string, "version"?: string, "contact"?: string,"size"?: number,"top"?: number,"align"?: "left|center|right"}"#),
        CommandSpec::new("script.preset", "Manuskriptformat", "Manuskript", settings::preset)
            .params(r#"{"format": screenplay preset, "saveAs"?: string} or {"load": string}"#),
        CommandSpec::new("script.boldSpeakers", "Fed skrift på talernavne", "Manuskript", settings::bold_speakers)
            .params(r#"{"value": boolean}"#)
            .when(|s| s.doc.styles.get(Element::Character.id()).is_none().then_some("Åbn et manuskript først")),
        CommandSpec::new("script.remember", "Gem taler til andre manuskripter", "Manuskript", settings::remember)
            .params(r#"{"name": string}"#)
            .pure(),
        CommandSpec::new("script.element", "Manuskriptelement", "Manuskript", apply)
            .params(
                r#"{"element": "ScriptSceneNumber|ScriptScene|ScriptAction|ScriptCharacter|ScriptDialogue|ScriptParenthetical|ScriptTransition"}"#,
            )
            .when(body_only),
        CommandSpec::new("script.cycleElement", "Næste manuskriptelement", "Manuskript", |s, v| {
            let backwards = p::bool(v, "backwards").unwrap_or(false);
            let element = current(s).map_or(Element::Scene, |element| element.cycle(backwards));
            apply(s, &json!({"element": element.id()}))
        })
        .params(r#"{"backwards"?: bool}"#)
        .when(body_only),
    ]
}

fn apply(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "element")?;
    let element = Element::from_id(id).ok_or_else(|| CmdError::Params("unknown screenplay element".into()))?;
    install_styles(&mut s.doc);
    // Use the existing style command for restriction checks, pending formatting and selection.
    // The outer script command already owns the undo checkpoint.
    s.join_next_undo();
    s.run("para.style", &json!({"style": element.id()}))?;
    // Imported direct paragraph formatting must not override the chosen script element.
    for path in super::selected_paths(s) {
        let para = s.doc.para_mut(s.sel.focus.story, &path)?;
        para.props = wordcraft_doc::ParaProps { style: Some(element.id().into()), ..Default::default() };
        para.touch();
    }
    super::sel_result(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_uses_printable_title_formatting() {
        let mut s = Session::new(crate::screenplay::blank_document());
        s.run("script.cover", &json!({"title":"Ved søen","author":"Anna","size":42,"top":40,"align":"right"})).unwrap();
        let p = s.doc.para_at(&wordcraft_doc::Pos::body(0, 0)).unwrap();
        assert_eq!(p.runs.first().unwrap().props.size, Some(42.));
        assert_eq!(p.props.align, Some(wordcraft_doc::props::Align::Right));
        assert!((p.props.space_before.unwrap() + s.doc.last_section.margin_top - s.doc.last_section.page_h * 0.4).abs() < 0.1);
    }

    #[test]
    fn elements_cycle_both_ways_without_changing_text_and_undo() {
        let mut s = Session::new(crate::screenplay::blank_document());
        s.run("text.insert", &json!({"text": "EXT. HAVN - NAT"})).unwrap();
        let before = s.doc.clone();
        let depth = s.undo_depth();
        s.run("script.cycleElement", &json!({})).unwrap();
        assert_eq!(s.undo_depth(), depth + 1);
        assert_eq!(current(&s), Some(Element::Action));
        assert_eq!(s.doc.para_at(&s.sel.focus).unwrap().text, "EXT. HAVN - NAT");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc, before);
        s.run("script.cycleElement", &json!({"backwards": true})).unwrap();
        assert_eq!(current(&s), Some(Element::Transition));
    }

    #[test]
    fn invalid_element_leaves_document_unchanged() {
        let mut s = Session::new(crate::screenplay::sample_document());
        let before = s.doc.clone();
        assert!(s.run("script.element", &json!({"element": "invalid"})).is_err());
        assert_eq!(s.doc, before);
    }

    #[test]
    fn script_styles_and_next_elements_survive_json_and_docx() {
        let original = crate::screenplay::sample_document();
        let bytes = serde_json::to_vec(&original).unwrap();
        let reopened: wordcraft_doc::Document = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(reopened, original);
        let bytes = crate::io::save_bytes("draft.docx", &original).unwrap();
        let reopened = crate::io::open_bytes("draft.docx", &bytes).unwrap();
        for element in Element::ALL {
            let style = reopened.styles.get(element.id()).unwrap();
            assert_eq!(style.next.as_deref(), Some(element.next().id()));
        }
    }

    #[test]
    fn speaker_bold_changes_existing_and_future_cues_only() {
        use wordcraft_doc::{Pos, StoryRef};

        let mut s = Session::new(crate::screenplay::sample_document());
        let cue = Pos::body(3, 0);
        let action = Pos::body(2, 0);
        let dialogue = Pos::body(4, 0);
        let para = s.doc.para_mut(StoryRef::Body, &cue.path).unwrap();
        para.format(0, para.len(), &|props| props.bold = Some(false)).unwrap();
        let is_bold = |s: &Session, pos: &Pos| {
            let para = s.doc.para_at(pos).unwrap();
            s.doc.styles.resolve_char(para.props.style.as_deref(), para.props_of_char(0)).bold
        };
        assert!(!is_bold(&s, &cue));
        let depth = s.undo_depth();
        s.run("script.boldSpeakers", &json!({"value": true})).unwrap();
        assert_eq!(s.undo_depth(), depth + 1);
        assert!(is_bold(&s, &cue));
        assert!(is_bold(&s, &Pos::body(16, 0)));
        assert!(!is_bold(&s, &action));
        assert!(!is_bold(&s, &dialogue));
        s.run("edit.undo", &json!({})).unwrap();
        assert!(!is_bold(&s, &cue));
        s.run("edit.redo", &json!({})).unwrap();
        assert!(is_bold(&s, &cue));

        let bytes = crate::io::save_bytes("script.docx", &s.doc).unwrap();
        let doc = crate::io::open_bytes("script.docx", &bytes).unwrap();
        let mut s = Session::new(doc);
        assert!(is_bold(&s, &cue));
        let index = s.doc.body.len() - 1;
        let off = s.doc.para_at(&Pos::body(index, 0)).unwrap().len();
        s.sel = crate::Selection::caret(Pos::body(index, off));
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.tab", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "Anna"})).unwrap();
        let new_cue = Pos::body(index + 1, 0);
        assert!(is_bold(&s, &new_cue));
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "Anna er mit navn."})).unwrap();
        assert!(!is_bold(&s, &Pos::body(index + 2, 0)));
        s.run("script.boldSpeakers", &json!({"value": false})).unwrap();
        assert!(!is_bold(&s, &cue));
        assert!(!is_bold(&s, &new_cue));
    }
}
