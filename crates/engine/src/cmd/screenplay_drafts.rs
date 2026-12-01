use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use serde_json::{Value, json};
use wordcraft_doc::{Block, Document, Pos};

use crate::{CmdError, CmdResult, Selection, Session, p};

const MAX_SCENES: usize = 2_000;
const PREVIEW_CHARS: usize = 2_000;

struct Scene {
    range: Range<usize>,
    title: String,
    key: String,
}

fn scenes(doc: &Document) -> Result<Vec<Scene>, CmdError> {
    let mut starts = crate::screenplay::scene_starts(doc).peekable();
    let mut scenes = Vec::new();
    while let Some(start) = starts.next() {
        if scenes.len() == MAX_SCENES {
            return Err(CmdError::Failed("Kladdesammenligning understøtter op til 2.000 scener.".into()));
        }
        let end = starts.peek().copied().unwrap_or(doc.body.len());
        let Some(heading) = doc.body.get(start).and_then(|b| b.as_para()) else { continue };
        let mut title: String = heading.text.trim().chars().take(180).collect();
        if heading.props.style.as_deref() == Some(crate::screenplay::Element::SceneNumber.id())
            && let Some(subtitle) = doc.body.get(start + 1).and_then(|b| b.as_para())
            && subtitle.props.style.as_deref() == Some(crate::screenplay::Element::Scene.id())
        {
            title.push_str(" · ");
            title.extend(subtitle.text.trim().chars().take(180));
        }
        scenes.push(Scene { range: start..end, key: title.to_uppercase(), title });
    }
    Ok(scenes)
}

impl Scene {
    fn blocks<'a>(&self, doc: &'a Document) -> &'a [std::sync::Arc<Block>] {
        doc.body.get(self.range.clone()).unwrap_or_default()
    }

    fn preview(&self, doc: &Document) -> String {
        self.blocks(doc)
            .iter()
            .filter_map(|b| b.as_para())
            .flat_map(|para| para.text.chars().chain(std::iter::once('\n')))
            .take(PREVIEW_CHARS)
            .collect()
    }

    fn token(&self, doc: &Document) -> String {
        let mut hash = DefaultHasher::new();
        for block in self.blocks(doc) {
            if let Some(para) = block.as_para() {
                para.text.hash(&mut hash);
                para.props.style.hash(&mut hash);
            }
        }
        format!("{:016x}", hash.finish())
    }
}

fn open_draft(s: &Session, v: &Value) -> Result<Document, CmdError> {
    let path = std::path::Path::new(p::req_str(v, "path")?);
    if !path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("docx")) {
        return Err(CmdError::Params("Vælg en manuskriptkladde i DOCX-format.".into()));
    }
    crate::io::open_path_with(path, s.password.as_ref().map(crate::io::Password::as_str)).map(|(doc, _)| doc).map_err(CmdError::Failed)
}

pub(super) fn compare(s: &mut Session, v: &Value) -> CmdResult {
    let draft = open_draft(s, v)?;
    compare_scenes(&s.doc, &draft)
}

fn compare_scenes(current: &Document, draft: &Document) -> CmdResult {
    let old = scenes(draft)?;
    let new = scenes(current)?;
    if old.is_empty() {
        return Err(CmdError::Failed("Kladden indeholder ingen genkendte manuskriptscener.".into()));
    }
    let mut new_by_key = BTreeMap::<&str, Vec<&Scene>>::new();
    for scene in &new {
        new_by_key.entry(&scene.key).or_default().push(scene);
    }
    let mut old_counts = BTreeMap::<&str, usize>::new();
    for scene in &old {
        *old_counts.entry(&scene.key).or_default() += 1;
    }
    let mut seen = BTreeSet::new();
    let mut differences = Vec::new();
    for scene in &old {
        let matches = new_by_key.get(scene.key.as_str()).map(Vec::as_slice).unwrap_or_default();
        seen.insert(scene.key.as_str());
        let (status, current_preview, recoverable) = match matches {
            [] => ("missing", String::new(), !scene.key.is_empty() && old_counts.get(scene.key.as_str()) == Some(&1)),
            [other] if old_counts.get(scene.key.as_str()) == Some(&1) => {
                if scene.token(draft) == other.token(current) {
                    continue;
                }
                ("changed", other.preview(current), false)
            }
            _ => ("ambiguous", String::new(), false),
        };
        differences.push(json!({
            "title": scene.title, "status": status, "draft": scene.preview(draft), "current": current_preview,
            "restore": recoverable.then(|| json!({"block": scene.range.start, "token": scene.token(draft)})),
        }));
    }
    for scene in new.iter().filter(|scene| !seen.contains(scene.key.as_str())) {
        differences.push(json!({"title": scene.title, "status": "added", "current": scene.preview(current)}));
    }
    Ok(json!(differences))
}

pub(super) fn restore(s: &mut Session, v: &Value) -> CmdResult {
    if s.doc.settings.track_changes {
        return Err(CmdError::Failed("Slå registrering af ændringer fra for at hente scenen.".into()));
    }
    let start = p::u64(v, "block").and_then(|n| usize::try_from(n).ok()).ok_or_else(|| CmdError::Params("Vælg en scene fra kladden.".into()))?;
    let token = p::req_str(v, "token")?;
    let draft = open_draft(s, v)?;
    restore_scene(s, draft, start, token)
}

fn restore_scene(s: &mut Session, mut draft: Document, start: usize, token: &str) -> CmdResult {
    let old = scenes(&draft)?;
    let new = scenes(&s.doc)?;
    let index =
        old.iter().position(|scene| scene.range.start == start).ok_or_else(|| CmdError::Failed("Scenen findes ikke længere i kladden.".into()))?;
    let scene = old.get(index).ok_or_else(|| CmdError::Failed("Scenen findes ikke længere i kladden.".into()))?;
    if scene.key.is_empty()
        || scene.token(&draft) != token
        || old.iter().filter(|other| other.key == scene.key).count() != 1
        || new.iter().any(|other| other.key == scene.key)
    {
        return Err(CmdError::Failed("Scenen kan ikke indsættes. Sammenlign kladden igen.".into()));
    }
    // Insert before the next unambiguous scene that survives in the current draft.
    let insert = old
        .iter()
        .skip(index + 1)
        .find_map(|next| {
            let mut matches = new.iter().filter(|other| next.key == other.key);
            let first = matches.next()?;
            matches.next().is_none().then_some(first.range.start)
        })
        .unwrap_or(s.doc.body.len());
    let blocks = scene.blocks(&draft);
    if blocks.iter().any(|block| block.as_para().is_some_and(|para| para.section.is_some())) {
        return Err(CmdError::Failed("Scenen indeholder et sektionsskift og skal hentes manuelt.".into()));
    }
    draft.body = blocks.to_vec();
    let fragment = s.doc.adopt(draft);
    let recovered = s.doc.adopt_fragment(&fragment).into_iter().map(std::sync::Arc::new);
    s.doc.body.splice(insert..insert, recovered);
    s.sel = Selection::caret(Pos::body(insert, 0));
    s.goal_x = None;
    super::super::sel_result(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_a_removed_scene_and_recovers_it_with_one_undo() {
        let draft = crate::screenplay::sample_document();
        let mut current = draft.clone();
        current.body.drain(14..21);
        let comparison = compare_scenes(&current, &draft).unwrap();
        let row = &comparison[0];
        assert_eq!(comparison.as_array().unwrap().len(), 1);
        assert_eq!(row["status"], "missing");
        let token = row["restore"]["token"].as_str().unwrap();
        let mut session = Session::new(current.clone());
        assert!(restore_scene(&mut session, draft.clone(), 14, "stale").is_err());
        assert_eq!(session.doc, current);
        session.checkpoint("Hent scene fra kladde");
        restore_scene(&mut session, draft.clone(), 14, token).unwrap();
        assert_eq!(session.doc.body, draft.body);
        assert!(restore_scene(&mut session, draft, 14, token).is_err());
        assert!(session.undo());
        assert_eq!(session.doc, current);
    }
}
