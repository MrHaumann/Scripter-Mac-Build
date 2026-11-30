use super::{Element, current};
use crate::Selection;
use crate::cmd::split_para;
use crate::{CmdError, Session};
use wordcraft_doc::{Pos, StoryRef};

pub fn style_at(s: &mut Session, element: Element) -> Result<(), CmdError> {
    crate::screenplay::install_styles(&mut s.doc);
    let at = &s.sel.focus;
    let p = s.doc.para_mut(at.story, &at.path)?;
    p.props.style = Some(element.id().into());
    p.touch();
    Ok(())
}

pub fn recognize_location(s: &mut Session) -> Result<bool, CmdError> {
    if current(s) != Some(Element::Action) || s.sel.focus.story != StoryRef::Body || s.sel.focus.path.cell().is_some() {
        return Ok(false);
    }
    let Some(text) = s.doc.para_at(&s.sel.focus).map(|p| p.text.as_str()) else { return Ok(false) };
    if ["int.", "ext."].iter().any(|prefix| text.get(..prefix.len()).is_some_and(|s| s.eq_ignore_ascii_case(prefix))) {
        style_at(s, Element::Scene)?;
        return Ok(true);
    }
    Ok(false)
}

pub fn empty_cue(s: &Session) -> bool {
    let at = &s.sel.focus;
    let previous_style = |offset| {
        at.path
            .last()
            .checked_sub(offset)
            .and_then(|i| s.doc.para_at(&Pos::body(i, 0)))
            .and_then(|p| p.props.style.as_deref())
            .and_then(Element::from_id)
    };
    s.sel.is_collapsed()
        && at.story == StoryRef::Body
        && at.path.cell().is_none()
        && current(s) == Some(Element::Dialogue)
        && s.doc.para_at(at).is_some_and(|p| p.is_empty())
        && (previous_style(1) == Some(Element::Character)
            || (previous_style(1) == Some(Element::Parenthetical) && previous_style(2) == Some(Element::Character)))
}

fn advance(s: &mut Session) -> Result<(), CmdError> {
    let next = split_para(s, &s.sel.focus.clone())?;
    s.sel = Selection::caret(next);
    s.goal_x = None;
    Ok(())
}

pub fn finish_line(s: &mut Session, explicit: bool) -> Result<bool, CmdError> {
    let at = s.sel.focus.clone();
    if !s.sel.is_collapsed() || at.story != StoryRef::Body || at.path.cell().is_some() {
        return Ok(false);
    }
    let Some(element) = current(s) else { return Ok(false) };
    let Some(p) = s.doc.para_at(&at) else { return Ok(false) };
    if at.off != p.len() || p.len() > 512 || !p.objects.is_empty() {
        return Ok(false);
    }
    let text = p.text.trim();
    if matches!(element, Element::Action | Element::Scene)
        && text.split_once(' ').is_some_and(|(s, n)| s.eq_ignore_ascii_case("scene") && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    {
        style_at(s, Element::SceneNumber)?;
        advance(s)?;
        return Ok(true);
    }
    // A scene heading is a name, so Enter keeps the author's spelling and punctuation.
    if element == Element::Scene && !explicit && !text.is_empty() {
        advance(s)?;
        return Ok(true);
    }
    if element != Element::Action && element != Element::Character {
        return Ok(false);
    }
    let paren = text.find(" (").filter(|_| text.ends_with(')'));
    let name = paren.and_then(|i| text.get(..i)).unwrap_or(text).trim();
    if name.is_empty() || name.len() > 256 {
        return Ok(false);
    }
    let can_register = name.chars().any(char::is_alphabetic) && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '\'' | '’'));
    let upper = name.to_uppercase();
    if !explicit
        && element != Element::Character
        && (!can_register
            || (!crate::screenplay::dictionary_cue(&name.to_lowercase())
                && !s.prefs.screenplay_names.contains(&upper)
                && !crate::screenplay::speakers(&s.doc).contains(&upper)))
    {
        return Ok(false);
    }
    let learn = (explicit || element == Element::Character) && can_register && upper.len() <= 256;
    let split = paren.map(|i| p.text.len() - p.text.trim_start().len() + i);
    style_at(s, Element::Character)?;
    if let Some(i) = split {
        let p = s.doc.para_mut(at.story, &at.path)?;
        p.delete(i, i + 1)?;
        let next = split_para(s, &Pos { off: i, ..at })?;
        s.sel = Selection::caret(next);
        style_at(s, Element::Parenthetical)?;
        let mut end = s.sel.focus.clone();
        end.off = s.doc.para_at(&end).map_or(0, |p| p.len());
        s.sel = Selection::caret(end);
    }
    advance(s)?;
    if learn && s.prefs.screenplay_names.len() < 16_384 {
        s.prefs.screenplay_names.insert(upper);
    }
    Ok(true)
}

fn action_end(s: &Session) -> bool {
    s.sel.is_collapsed() && current(s) == Some(Element::Action) && s.doc.para_at(&s.sel.focus).is_some_and(|p| p.len() == s.sel.focus.off)
}
pub(super) fn keep_action(s: &mut Session, _: &serde_json::Value) -> crate::CmdResult {
    if !action_end(s) {
        return Err(CmdError::Params("Markøren skal stå efter handlingen".into()));
    }
    advance(s)?;
    crate::cmd::sel_result(s)
}
pub(super) fn accept_cue(s: &mut Session, v: &serde_json::Value) -> crate::CmdResult {
    let name = crate::p::req_str(v, "name")?;
    if !action_end(s) || name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
        return Err(CmdError::Params("Ugyldigt talervalg".into()));
    }
    let end = s.sel.focus.clone();
    s.sel = Selection { anchor: Pos { off: 0, ..end.clone() }, focus: end };
    crate::cmd::type_text(s, name)?;
    finish_line(s, true)?;
    crate::cmd::sel_result(s)
}

pub(super) fn complete_scene(s: &mut Session, v: &serde_json::Value) -> crate::CmdResult {
    let heading = crate::p::req_str(v, "heading")?;
    let at = s.sel.focus.clone();
    let valid = s.sel.is_collapsed()
        && current(s) == Some(Element::Scene)
        && heading.len() <= 512
        && !heading.chars().any(char::is_control)
        && s.doc.para_at(&at).filter(|para| para.len() <= 512).is_some_and(|para| {
            let prefix = para.text.to_uppercase();
            at.off == para.len() && !prefix.trim().is_empty() && para.objects.is_empty() && heading.to_uppercase().starts_with(&prefix)
        });
    if !valid {
        return Err(CmdError::Params("Ugyldigt forslag til sceneoverskrift".into()));
    }
    s.sel = Selection { anchor: Pos { off: 0, ..at.clone() }, focus: at };
    crate::cmd::type_text(s, heading)?;
    if crate::p::bool(v, "advance").unwrap_or(false) {
        advance(s)?;
    }
    crate::cmd::sel_result(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tab_registers_a_new_taler_for_other_screenplays() {
        let mut s = Session::new(crate::screenplay::blank_document());
        s.run("text.insert", &json!({"text":"EXT. SKOV - NAT"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.insert", &json!({"text":"Zafiria"})).unwrap();
        s.run("text.tab", &json!({})).unwrap();
        assert!(s.prefs.screenplay_names.contains("ZAFIRIA"));
        s.run("file.new", &json!({"template":"screenplay"})).unwrap();
        s.run("text.insert", &json!({"text":"EXT. SKOV - NAT"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.insert", &json!({"text":"Zafiria"})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        assert_eq!(current(&s), Some(Element::Dialogue));
    }

    #[test]
    fn scene_completion_preserves_style_and_can_advance_in_one_undo_step() {
        for advance in [false, true] {
            let mut s = Session::new(crate::screenplay::blank_document());
            s.run("text.insert", &json!({"text":"ext. sk"})).unwrap();
            s.run("script.completeScene", &json!({"heading":"EXT. SKOV - AFTEN","advance":advance})).unwrap();

            let heading = s.doc.para_at(&Pos::body(0, 0)).unwrap();
            assert_eq!(heading.text, "EXT. SKOV - AFTEN");
            assert_eq!(heading.props.style.as_deref(), Some(Element::Scene.id()));
            if advance {
                assert_eq!(current(&s), Some(Element::Action));
                assert_eq!(s.sel.focus, Pos::body(1, 0));
            } else {
                assert_eq!(s.sel.focus, Pos::body(0, heading.len()));
            }

            s.run("edit.undo", &json!({})).unwrap();
            assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "ext. sk");
            assert_eq!(s.doc.body.len(), 1);
        }
    }

    #[test]
    fn completion_refuses_to_change_dialogue_or_insert_unmatched_headings() {
        let mut s = Session::new(crate::screenplay::blank_document());
        s.run("text.insert", &json!({"text":"ext. sk"})).unwrap();
        assert!(s.run("script.completeScene", &json!({"heading":"INT. STUE"})).is_err());
        s.run("script.element", &json!({"element":Element::Dialogue.id()})).unwrap();
        assert!(s.run("script.completeScene", &json!({"heading":"EXT. SKOV - NAT"})).is_err());
        assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().text, "ext. sk");
    }
}
