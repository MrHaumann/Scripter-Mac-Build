use std::ops::Range;

use serde_json::{Value, json};
use wordcraft_doc::{Pos, StoryRef};

use super::Element;
use crate::{CmdError, CmdResult, Session, p};

const MAX_CHANGES: usize = 20_000;

pub fn cue_name(text: &str) -> &str {
    let text = text.trim();
    text.find(" (").filter(|_| text.ends_with(')')).and_then(|at| text.get(..at)).unwrap_or(text).trim_end()
}

pub fn lines<'a>(s: &'a Session, name: &str) -> impl Iterator<Item = (usize, String)> + use<'a> {
    let name = name.trim().to_uppercase();
    let mut speaking = false;
    s.doc.body.iter().enumerate().filter_map(move |(block, node)| {
        let Some(para) = node.as_para() else {
            speaking = false;
            return None;
        };
        match para.props.style.as_deref().and_then(Element::from_id) {
            Some(Element::Character) => speaking = cue_name(&para.text).to_uppercase() == name,
            Some(Element::Parenthetical) => (),
            Some(Element::Dialogue) if speaking => return Some((block, para.text.chars().take(240).collect())),
            _ => speaking = false,
        }
        None
    })
}

pub fn find_lines(s: &mut Session, v: &Value) -> CmdResult {
    let name = name(v, "name")?;
    Ok(json!(lines(s, name).take(2_000).collect::<Vec<_>>()))
}

fn name<'a>(v: &'a Value, key: &str) -> Result<&'a str, CmdError> {
    let value = p::req_str(v, key)?.trim();
    if value.is_empty()
        || value.len() > 256
        || !value.chars().any(char::is_alphanumeric)
        || value.chars().any(|c| c.is_control() || matches!(c, '(' | ')'))
    {
        return Err(CmdError::Params("Skriv et navn uden parenteser eller linjeskift.".into()));
    }
    Ok(value)
}

const GROUPS: [&str; 3] = ["cues", "action", "dialogue"];

struct Edit {
    block: usize,
    span: Range<usize>,
    group: usize,
}

fn edits(s: &Session, old: &str) -> Result<Vec<Edit>, CmdError> {
    let old_len = old.chars().count();
    let old = old.to_uppercase();
    let mut edits = Vec::new();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    for (block, node) in s.doc.body.iter().enumerate() {
        let Some(para) = node.as_para() else { continue };
        let text = para.text.as_str();
        let kind = para.props.style.as_deref().and_then(Element::from_id);
        let group = match kind {
            Some(Element::Character) => {
                let name = cue_name(text);
                if name.to_uppercase() == old {
                    let start = text.len() - text.trim_start().len();
                    edits.push(Edit { block, span: start..start + name.len(), group: 0 });
                }
                continue;
            }
            Some(Element::Action) => 1,
            Some(Element::Dialogue) => 2,
            _ => continue,
        };
        let mut previous_is_word = false;
        let mut last_end = 0;
        for (start, c) in text.char_indices() {
            if !previous_is_word
                && word(c)
                && start >= last_end
                && let Some(tail) = text.get(start..)
            {
                let len = tail.char_indices().nth(old_len).map_or(tail.len(), |(off, _)| off);
                if let Some((candidate, rest)) = tail.split_at_checked(len)
                    && !rest.starts_with(word)
                    && candidate.to_uppercase() == old
                {
                    last_end = start + len;
                    edits.push(Edit { block, span: start..last_end, group });
                    if edits.len() > MAX_CHANGES {
                        return Err(CmdError::Failed("Der er for mange forekomster til én omdøbning.".into()));
                    }
                }
            }
            previous_is_word = word(c);
        }
    }
    if edits.len() > MAX_CHANGES || !edits.iter().any(|edit| edit.group == 0) {
        return Err(CmdError::Failed("Vælg en taler fra manuskriptet.".into()));
    }
    Ok(edits)
}

pub fn preview(s: &mut Session, v: &Value) -> CmdResult {
    let old = name(v, "name")?;
    let replacement = p::str(v, "replacement").map(|_| name(v, "replacement")).transpose()?;
    let edits = edits(s, old)?;
    let mut summaries = [Vec::new(), Vec::new(), Vec::new()];
    let mut counts = [0; 3];
    for edit in edits {
        let Some(count) = counts.get_mut(edit.group) else { continue };
        *count += 1;
        if let Some(examples) = summaries.get_mut(edit.group)
            && examples.len() < 5
            && let Some(text) = s.doc.para_at(&Pos::body(edit.block, 0)).map(|p| p.text.as_str())
        {
            let start = text.get(..edit.span.start).unwrap_or_default();
            let original = text.get(edit.span.clone()).unwrap_or_default();
            let end = text.get(edit.span.end..).unwrap_or_default();
            let lead: String = start.chars().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect();
            let tail: String = end.chars().take(65).collect();
            let old = format!("{lead}{original}{tail}");
            if let Some(replacement) = replacement {
                let replacement = if edit.group == 0 { replacement.to_uppercase() } else { replacement.to_owned() };
                examples.push(format!("{old} → {lead}{replacement}{tail}"));
            } else {
                examples.push(old);
            }
        }
    }
    Ok(json!({"revision": s.rev(), "counts": counts, "examples": summaries}))
}

pub fn rename(s: &mut Session, v: &Value) -> CmdResult {
    let old = name(v, "name")?;
    let new = name(v, "replacement")?;
    if p::u64(v, "revision") != Some(s.rev()) {
        return Err(CmdError::Failed("Manuskriptet har ændret sig. Vis ændringerne igen.".into()));
    }
    if s.doc.settings.track_changes {
        return Err(CmdError::Failed("Slå registrering af ændringer fra for at omdøbe taleren.".into()));
    }
    let changes = edits(s, old)?;
    let mut applied = 0;
    for edit in changes.into_iter().rev() {
        if edit.group != 0 && !GROUPS.get(edit.group).and_then(|key| p::bool(v, key)).unwrap_or(false) {
            continue;
        }
        let para = s.doc.para_mut(StoryRef::Body, &Pos::body(edit.block, 0).path)?;
        let replacement = if edit.group == 0 { new.to_uppercase() } else { new.to_owned() };
        let props = para.props_at(edit.span.start).clone();
        para.delete(edit.span.start, edit.span.end)?;
        para.insert_text(edit.span.start, &replacement, &props)?;
        applied += 1;
    }
    s.clamp_selection();
    Ok(json!({"changed": applied}))
}

pub fn suggestion(s: &mut Session, v: &Value) -> CmdResult {
    let places = match p::req_str(v, "kind")? {
        "place" => true,
        "speaker" => false,
        _ => return Err(CmdError::Params("Vælg taler eller sted.".into())),
    };
    let old = p::str(v, "old").map(|text| text.trim().to_uppercase());
    let value = p::str(v, "value").map(str::trim).filter(|text| !text.is_empty());
    let limit = if places { 512 } else { 256 };
    let list = if places { &mut s.prefs.screenplay_places } else { &mut s.prefs.screenplay_names };
    if value.is_some_and(|text| text.len() > limit || text.chars().any(char::is_control))
        || (list.len() >= 16_384 && old.as_ref().is_none_or(|text| !list.contains(text)))
    {
        return Err(CmdError::Params("Forslaget er for langt, eller listen er fuld.".into()));
    }
    if let Some(old) = old {
        list.remove(&old);
    }
    if let Some(text) = value {
        list.insert(text.to_uppercase());
    }
    Ok(json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use wordcraft_doc::{Block, Paragraph};

    #[test]
    fn rename_separates_cues_action_and_dialogue_and_keeps_cue_extensions() {
        let mut doc = crate::screenplay::blank_document();
        doc.body = [
            (Element::Scene, "INT. STUE - DAG"),
            (Element::Action, "Anna ser Annabelle."),
            (Element::Character, "ANNA (V.O.)"),
            (Element::Parenthetical, "(stille)"),
            (Element::Dialogue, "Anna er her."),
            (Element::Dialogue, "Jeg bliver."),
        ]
        .into_iter()
        .map(|(kind, text)| Arc::new(Block::Para(Paragraph::with_text(text, Default::default()).styled(kind.id()))))
        .collect();
        let mut s = Session::new(doc.clone());
        assert_eq!(lines(&s, "Anna").count(), 2);
        let before = s.run("script.renameSpeakerPreview", &json!({"name":"Anna"})).unwrap();
        assert_eq!(before["counts"], json!([1, 1, 1]));
        s.run("script.renameSpeaker", &json!({"name":"Anna","replacement":"Ida","revision":before["revision"],"action":true})).unwrap();
        let text = |s: &Session, i| s.doc.para_at(&Pos::body(i, 0)).unwrap().text.clone();
        assert_eq!(text(&s, 1), "Ida ser Annabelle.");
        assert_eq!(text(&s, 2), "IDA (V.O.)");
        assert_eq!(text(&s, 4), "Anna er her.");
        assert_eq!(s.undo_depth(), 1);
        assert!(s.undo());
        assert_eq!(s.doc, doc);
    }
}
