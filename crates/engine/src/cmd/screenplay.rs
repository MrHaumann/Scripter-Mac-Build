//! Manuscript formatting goes through the command registry, including keyboard cycling.

#[path = "screenplay_input.rs"]
mod input;
pub(crate) use input::{empty_cue, finish_line, recognize_location, style_at};
use serde_json::{Value, json};

use crate::screenplay::{Element, install_styles};
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

#[path = "screenplay_settings.rs"]
mod settings;

#[path = "screenplay_drafts.rs"]
mod drafts;

#[path = "screenplay_import.rs"]
mod import;
pub use import::format_available;

#[path = "screenplay_people.rs"]
pub mod people;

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
        CommandSpec::new("script.formatImported", "Formatér som manuskript", "Manuskript", import::format)
            .params(r#"{"range"?: [start block, end block exclusive]}"#)
            .when(import::blocked),
        CommandSpec::new("script.suggestion", "Rediger personlige forslag", "Manuskript", people::suggestion)
            .params(r#"{"kind": "speaker|place", "old"?: string, "value"?: string}"#).pure(),
        CommandSpec::new("script.speakerLines", "Find talerens replikker", "Manuskript", people::find_lines)
            .params(r#"{"name": string}"#).pure(),
        CommandSpec::new("script.renameSpeakerPreview", "Vis navneændringer", "Manuskript", people::preview)
            .params(r#"{"name": string, "replacement"?: string}"#).pure(),
        CommandSpec::new("script.renameSpeaker", "Omdøb taler", "Manuskript", people::rename)
            .params(r#"{"name": string, "replacement": string, "revision": number, "action"?: boolean, "dialogue"?: boolean}"#),
        CommandSpec::new("script.assignSceneNumbers", "Tildel faste scenenumre", "Manuskript", assign_scene_numbers),
        CommandSpec::new("script.compareDraft", "Sammenlign kladde", "Manuskript", drafts::compare)
            .params(r#"{"path": string (DOCX draft)}"#).pure(),
        CommandSpec::new("script.restoreScene", "Hent scene fra kladde", "Manuskript", drafts::restore)
            .params(r#"{"path": string, "block": unsigned integer, "token": string}"#),
        CommandSpec::new("script.saveDraft", "Gem navngiven kladde", "Manuskript", save_draft)
            .params(r#"{"path": string (new DOCX file)}"#)
            .when(|_| cfg!(target_arch = "wasm32").then_some("Kladder gemmes i skrivebordsappen"))
            .pure(),
        CommandSpec::new("script.moveScene", "Flyt scene", "Manuskript", move_scene)
            .params(r#"{"block": unsigned integer, "direction": "up|down"}"#)
            .when(|s| s.doc.settings.track_changes.then_some("Slå registrering af ændringer fra for at flytte en scene")),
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

fn assign_scene_numbers(s: &mut Session, _: &Value) -> CmdResult {
    use wordcraft_doc::{Paragraph, Pos, para_block};
    if s.doc.settings.track_changes {
        return Err(CmdError::Failed("Slå registrering af ændringer fra for at tildele scenenumre.".into()));
    }
    let mut latest = 0u32;
    let mut missing = Vec::new();
    for at in crate::screenplay::scene_starts(&s.doc) {
        let Some(para) = s.doc.body.get(at).and_then(|b| b.as_para()) else { continue };
        if para.props.style.as_deref() == Some(Element::SceneNumber.id()) {
            let text = para.text.trim();
            let text = text.split_whitespace().last().unwrap_or_default();
            let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(number) = digits.parse::<u32>() {
                latest = latest.max(number);
            }
        } else if !para.text.trim().is_empty() {
            missing.push(at);
        }
    }
    if missing.is_empty() {
        return Ok(json!({"assigned":0}));
    }
    let count = u32::try_from(missing.len()).map_err(|_| CmdError::Failed("For mange scener.".into()))?;
    let mut number = latest.checked_add(count).ok_or_else(|| CmdError::Failed("Scenenumrene er for høje.".into()))?;
    install_styles(&mut s.doc);
    for &at in missing.iter().rev() {
        // Only previously unnumbered scenes receive a label. Moving a scene carries its label along.
        let para = Paragraph::with_text(&format!("SCENE {number}"), Default::default()).styled(Element::SceneNumber.id());
        s.doc.body.insert(at, para_block(para));
        number = number.saturating_sub(1);
    }
    if let Some(first) = missing.first().copied() {
        s.sel = crate::Selection::caret(Pos::body(first, 0));
        s.goal_x = None;
    }
    Ok(json!({"assigned":count}))
}

fn save_draft(s: &mut Session, v: &Value) -> CmdResult {
    let path = p::req_str(v, "path")?;
    if !std::path::Path::new(path).extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("docx")) {
        return Err(CmdError::Params("En navngiven kladde skal gemmes som .docx".into()));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::io::save_new_draft(path, &s.doc, s.password.as_ref().map(crate::io::Password::as_str)).map_err(CmdError::Failed)?;
        Ok(json!({"path": path}))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        Err(CmdError::Disabled("Kladder gemmes i skrivebordsappen".into()))
    }
}

fn move_scene(s: &mut Session, v: &Value) -> CmdResult {
    let start = v
        .get("block")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| CmdError::Params("expected a scene block".into()))?;
    let up = match p::req_str(v, "direction")? {
        "up" => true,
        "down" => false,
        _ => return Err(CmdError::Params("expected up or down".into())),
    };
    // Forced tracking can be enabled by the dispatcher after the command availability check.
    if s.doc.settings.track_changes {
        return Err(CmdError::Failed("Slå registrering af ændringer fra for at flytte en scene".into()));
    }
    let mut previous = None;
    let mut starts = crate::screenplay::scene_starts(&s.doc);
    if starts.by_ref().find(|&at| {
        if at < start {
            previous = Some(at);
        }
        at >= start
    }) != Some(start)
    {
        return Err(CmdError::Params("expected the start of a scene".into()));
    }
    let end = starts.next().unwrap_or(s.doc.body.len());
    let (lo, mid, hi, destination) = if up {
        let previous = previous.ok_or_else(|| CmdError::Failed("Scenen ligger allerede først".into()))?;
        (previous, start, end, previous)
    } else {
        if end == s.doc.body.len() {
            return Err(CmdError::Failed("Scenen ligger allerede sidst".into()));
        }
        let next_end = starts.next().unwrap_or(s.doc.body.len());
        (start, end, next_end, start + (next_end - end))
    };
    drop(starts);
    let blocks = s.doc.body.get_mut(lo..hi).ok_or_else(|| CmdError::Failed("Ugyldigt sceneområde".into()))?;
    // A section break owns page settings, so moving it can change the layout of other scenes.
    if blocks.iter().any(|b| b.as_para().is_some_and(|p| p.section.is_some())) {
        return Err(CmdError::Failed("Scener kan ikke flyttes hen over et sektionsskift".into()));
    }
    blocks.rotate_left(mid - lo);
    let at = wordcraft_doc::Pos::body(destination, 0);
    s.sel = crate::Selection::caret(at);
    s.goal_x = None;
    super::sel_result(s)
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

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn named_draft_is_a_new_file_and_keeps_the_current_manuscript() {
        let dir = std::env::temp_dir().join(format!("scripter-draft-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("First draft.docx");
        let mut s = Session::new(crate::screenplay::sample_document());
        let positions_before = crate::screenplay::scene_starts(&s.doc).collect::<Vec<_>>();
        let original = s.doc.clone();
        let params = json!({"path": path});
        s.run("script.saveDraft", &params).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let draft = crate::io::open_path(&path).unwrap();
        assert_eq!(crate::screenplay::scene_starts(&draft).collect::<Vec<_>>(), positions_before);
        assert!(s.run("script.saveDraft", &params).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(s.path.is_none());
        assert_eq!(s.doc, original);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn move_scene_keeps_numbered_headings_notes_and_dialogue_together_and_undoes() {
        use wordcraft_doc::{Block, Paragraph};
        let mut doc = crate::screenplay::blank_document();
        doc.body = [
            ("ScriptCovertitle", "Titel"),
            (Element::SceneNumber.id(), "SCENE 8"),
            (Element::Scene.id(), "EXT. HAVN - NAT"),
            (Element::Action.id(), "Det regner."),
            ("Normal", "Note: optages udendørs"),
            (Element::Scene.id(), "INT. STUE - DAG"),
            (Element::Character.id(), "IDA"),
            (Element::Parenthetical.id(), "(stille)"),
            (Element::Dialogue.id(), "Hej."),
            (Element::Scene.id(), "EXT. TAG - NAT"),
        ]
        .into_iter()
        .map(|(style, text)| Block::Para(Paragraph::with_text(text, Default::default()).styled(style)).into())
        .collect();
        assert_eq!(crate::screenplay::scene_starts(&doc).collect::<Vec<_>>(), [1, 5, 9]);
        let mut s = Session::new(doc.clone());
        assert!(s.run("script.moveScene", &json!({"block":2,"direction":"down"})).is_err());
        assert!(s.run("script.moveScene", &json!({"block":9,"direction":"down"})).is_err());
        assert_eq!(s.doc, doc);
        s.run("script.moveScene", &json!({"block":1,"direction":"down"})).unwrap();
        let mut expected = doc.clone();
        expected.body[1..9].rotate_left(4);
        assert_eq!(s.doc, expected);
        assert_eq!(s.sel.focus, wordcraft_doc::Pos::body(5, 0));
        assert_eq!(s.undo_depth(), 1);
        assert!(s.undo());
        assert_eq!(s.doc, doc);
        s.run("script.moveScene", &json!({"block":5,"direction":"up"})).unwrap();
        assert_eq!(s.doc, expected);
    }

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
