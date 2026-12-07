//! Recognize screenplay structure before changing a document or pasted fragment.

use std::{ops::Range, sync::Arc};

use serde_json::{Value, json};
use wordcraft_doc::props::{Align, CharProps};
use wordcraft_doc::{Block, Document, Paragraph, Pos, para_block};

use super::settings::{CoverField, cover_section};
use super::{Element, install_styles};
use crate::{CmdError, CmdResult, Selection, Session};

const MAX_LINES: usize = 20_000;
const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;
// Splitting a paragraph copies its remaining formatting runs. Cap splits per source paragraph.
const MAX_SOFT_LINES: usize = 128;
const MAX_SPLIT_BYTES: usize = 128 * 1024;

pub(super) fn blocked(s: &Session) -> Option<&'static str> {
    let settings = &s.doc.settings;
    if settings.protection.is_some() {
        Some("Slå dokumentbeskyttelse fra for at formatere manuskriptet")
    } else if settings.track_changes {
        Some("Slå registrering af ændringer fra for at formatere manuskriptet")
    } else {
        None
    }
}

pub fn format_available(s: &Session, range: Option<Range<usize>>) -> bool {
    blocked(s).is_none() && plan(&s.doc, range).is_some()
}

pub(super) fn format(s: &mut Session, params: &Value) -> CmdResult {
    if let Some(reason) = blocked(s) {
        return Err(CmdError::Disabled(reason.into()));
    }
    let range = params
        .get("range")
        .map(|value| {
            let [start, end] = value.as_array().map(Vec::as_slice).unwrap_or_default() else {
                return Err(CmdError::Params("Angiv første afsnit og slutgrænsen".into()));
            };
            let index = |v: &Value| v.as_u64().and_then(|n| usize::try_from(n).ok());
            match (index(start), index(end)) {
                (Some(start), Some(end)) if start < end && end <= s.doc.body.len() => Ok(start..end),
                _ => Err(CmdError::Params("Ugyldigt afsnitsinterval".into())),
            }
        })
        .transpose()?;
    let pasted = range.is_some();
    let Some(plan) = plan(&s.doc, range) else { return Ok(json!({"formatted": 0})) };
    let span = plan.span.clone();
    let end = span.end.saturating_sub(1);
    let len = s.doc.body.get(end).and_then(|b| b.as_para()).map_or(0, Paragraph::len);

    // Keep source paper and sections. For a plain document, use Scripter's binding and body margins.
    let mut page = s.doc.last_section.clone();
    if !pasted && plan.new_manuscript && s.doc.body.iter().all(|b| b.as_para().is_some_and(|p| p.section.is_none())) {
        if page.page_w >= 480. && page.page_h >= 640. {
            page.margin_left = 107.72;
            page.margin_right = 70.87;
            page.margin_top = 70.87;
            page.margin_bottom = 70.87;
        }
    }
    let top = (page.page_h / 3. - page.margin_top).max(0.);
    let mut formatted = 0;
    let mut output = Vec::new();
    let mut cover_end = None;
    let mut title = None;
    let mut author = None;
    for group in plan.lines.chunk_by(|a, b| a.block == b.block) {
        let Some(first) = group.first() else { continue };
        let Some(block) = s.doc.body.get(first.block) else { continue };
        let Some(source) = block.as_para().filter(|_| group.iter().any(|line| line.choice != Choice::Keep)) else {
            output.push(block.clone());
            continue;
        };
        let start = output.len();
        let mut tail = source.clone();
        let section = tail.section.take();
        let mut offset = 0;
        for line in group {
            let advance = line.bytes.start.saturating_sub(offset);
            if advance > 0 {
                tail = tail.split_off(advance)?;
            }
            let mut segment = if line.bytes.len() == tail.len() {
                std::mem::take(&mut tail)
            } else {
                let remainder = tail.split_off(line.bytes.len())?;
                std::mem::replace(&mut tail, remainder)
            };
            offset = line.bytes.end;
            if line.choice == Choice::Drop {
                continue;
            }
            if output.len() != start {
                segment.props.page_break_before = None;
            }
            match line.choice {
                Choice::Script(element) => {
                    trim(&mut segment, None)?;
                    apply(&mut segment, element.id());
                    if line.continues_dialogue {
                        segment.props.space_after = Some(0.);
                    }
                    formatted += 1;
                }
                Choice::Cover(field) => {
                    trim(&mut segment, Some(field))?;
                    apply(&mut segment, field.style());
                    field.format(&mut segment, 36., top, Align::Center);
                    if field == CoverField::Title {
                        title = Some(segment.text.clone());
                    } else if field == CoverField::Author {
                        author = Some(segment.text.clone());
                    }
                    cover_end = Some(output.len());
                    formatted += 1;
                }
                Choice::Keep | Choice::Drop => (),
            }
            output.push(para_block(segment));
        }
        if let Some(section) = section
            && start < output.len()
            && let Some(last) = output.last_mut()
            && let Block::Para(para) = Arc::make_mut(last)
        {
            para.section = Some(section);
        }
    }

    crate::cmd::controls::check_edit(s, &Pos::body(span.start, 0), &Pos::body(end, len))?;
    s.doc.last_section = page;
    install_styles(&mut s.doc);
    if let Some(index) = cover_end {
        for field in CoverField::ALL {
            field.install(&mut s.doc);
        }
        let starts_document = span.start == 0
            && output.get(..index).is_some_and(|blocks| blocks.iter().all(|block| block.as_para().is_some_and(|para| para.section.is_none())));
        if starts_document
            && let Some(Block::Para(para)) = output.get_mut(index).map(Arc::make_mut)
            && para.section.is_none()
        {
            para.section = Some(cover_section(&s.doc.last_section));
            if let Some(Block::Para(first_body)) = output.get_mut(index + 1).map(Arc::make_mut) {
                first_body.props.page_break_before = None;
                first_body.touch();
            }
        }
        if let Some(title) = title {
            s.doc.core.title = title;
        }
        if let Some(author) = author {
            s.doc.core.creator = author;
        }
    }
    let last = output.last().and_then(|b| b.as_para()).map_or(0, Paragraph::len);
    let output_len = output.len();
    s.doc.body.splice(span.clone(), output);
    let focus = if pasted {
        Pos::body(span.start + output_len.saturating_sub(1), last)
    } else {
        Pos::body(span.start + cover_end.map_or(0, |index| index + 1), 0)
    };
    s.sel = Selection::caret(focus);
    s.pending = None;
    s.goal_x = None;
    Ok(json!({
        "formatted": formatted,
        "scenes": crate::screenplay::scene_starts(&s.doc).count(),
        "speakers": crate::screenplay::speakers(&s.doc).len(),
        "cover": cover_end.is_some()
    }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Keep,
    Drop,
    Script(Element),
    Cover(CoverField),
}

struct Line<'a> {
    block: usize,
    bytes: Range<usize>,
    text: Option<&'a str>,
    current: Option<Element>,
    hint: Option<Element>,
    style: Option<&'a str>,
    indent: f32,
    centered: bool,
    choice: Choice,
    continues_dialogue: bool,
}

impl Line<'_> {
    fn blank(&self) -> bool {
        self.text == Some("")
    }
}

struct Plan<'a> {
    span: Range<usize>,
    lines: Vec<Line<'a>>,
    new_manuscript: bool,
}

fn plan(doc: &Document, range: Option<Range<usize>>) -> Option<Plan<'_>> {
    use Element::*;
    let pasted = range.is_some();
    let range = range.unwrap_or(0..doc.body.len());
    if range.len() > MAX_LINES {
        return None;
    }
    let whole_document =
        range.start == 0 && doc.body.get(range.end..).is_some_and(|tail| tail.iter().all(|block| block.as_para().is_some_and(Paragraph::is_empty)));
    let mut lines = read_lines(doc, range, pasted)?;
    let new_manuscript = !lines.iter().any(|line| line.current.is_some() && line.text.is_some_and(|text| !text.is_empty()));
    let first_scene = lines.iter().position(|line| line.hint == Some(Scene));
    let mut start = first_scene.unwrap_or(0);
    if first_scene.is_some() {
        // Keep a scene number and any opening transition with the following scene.
        for (i, line) in lines.iter().enumerate().take(start).rev() {
            if line.blank() {
                continue;
            }
            if matches!(line.hint, Some(SceneNumber | Transition)) {
                start = i;
            } else {
                break;
            }
        }
    } else if !pasted {
        return None;
    }
    let last_content = lines.iter().rposition(|line| line.text.is_some_and(|text| !text.is_empty()))?;
    let mut scenes = 0;
    let mut speech = 0;
    let mut speakers = 0;
    let mut anchored = false;
    let mut expect_speech = false;
    let mut dialogue_indent = None;
    let mut previous_dialogue: Option<usize> = None;
    let mut changed = false;
    let mut next = vec![None; lines.len()];
    let mut next_line = None;
    for (i, line) in lines.iter().enumerate().rev() {
        if let Some(slot) = next.get_mut(i) {
            *slot = next_line.filter(|&j| j <= i + 3);
        }
        if !line.blank() {
            next_line = line.text.map(|_| i);
        }
    }
    for i in start..=last_content {
        let Some(line) = lines.get(i) else { continue };
        let Some(text) = line.text else {
            expect_speech = false;
            dialogue_indent = None;
            previous_dialogue = None;
            continue;
        };
        if text.is_empty() {
            if let Some(line) = lines.get_mut(i) {
                line.choice = Choice::Drop;
            }
            dialogue_indent = None;
            previous_dialogue = None;
            continue;
        }

        let after = next.get(i).copied().flatten();
        let next_line = after.and_then(|j| lines.get(j));
        let next_is_direction = next_line.is_some_and(|line| line.hint == Some(Parenthetical) || line.text.is_some_and(parenthetical));
        let response = if next_is_direction { after.and_then(|j| next.get(j).copied().flatten()).and_then(|j| lines.get(j)) } else { next_line };
        let can_be_cue = response.is_some_and(|line| matches!(line.hint, None | Some(Dialogue)));
        let follows_dialogue = dialogue_indent.is_some_and(|indent: f32| (line.indent - indent).abs() <= 8.);
        let element = match line.hint {
            Some(SceneNumber) if !next_line.is_some_and(|line| line.hint == Some(Scene)) => Action,
            Some(element) => element,
            None if (expect_speech || follows_dialogue) && parenthetical(text) => Parenthetical,
            None if expect_speech => Dialogue,
            None if can_be_cue
                && cue(text, line.indent, line.centered)
                && (!follows_dialogue || line.centered || line.indent >= 36. || text.split_whitespace().count() == 1) =>
            {
                Character
            }
            None if follows_dialogue && line.indent < 18. && narrative_action(text) => Action,
            None if follows_dialogue => Dialogue,
            None => Action,
        };
        scenes += usize::from(element == Scene);
        speech += usize::from(element == Dialogue);
        speakers += usize::from(element == Character);
        if element == Character {
            anchored |= next_is_direction || line.indent >= 36. || line.centered || line.hint == Some(Character);
        }
        changed |= line.current != Some(element);
        let style_change = pasted || line.current != Some(element);
        let indent = line.indent;
        if let Some(line) = lines.get_mut(i).filter(|_| style_change) {
            line.choice = Choice::Script(element);
        }
        if element == Dialogue
            && let Some(previous) = previous_dialogue.and_then(|j| lines.get_mut(j))
            && previous.choice == Choice::Script(Dialogue)
        {
            previous.continues_dialogue = true;
        }
        previous_dialogue = (element == Dialogue).then_some(i);
        expect_speech = matches!(element, Character | Parenthetical);
        dialogue_indent = (element == Dialogue).then_some(indent);
    }
    let heading_with_content =
        scenes != 0 && lines.get(start..=last_content)?.iter().filter(|line| line.text.is_some_and(|t| !t.is_empty())).count() > 1;
    if !changed || !(heading_with_content || (pasted && speech > 0 && (speakers >= 2 || anchored))) {
        return None;
    }
    if whole_document
        && (new_manuscript || pasted)
        && let Some(prefix) = lines.get_mut(..start)
    {
        find_cover(prefix);
    }
    let first_change = lines.iter().find(|line| line.choice != Choice::Keep)?.block;
    let last_change = lines.iter().rfind(|line| line.choice != Choice::Keep)?.block;
    let span = first_change..last_change + 1;
    lines.retain(|line| span.contains(&line.block));
    Some(Plan { span, lines, new_manuscript })
}

fn read_lines(doc: &Document, range: Range<usize>, pasted: bool) -> Option<Vec<Line<'_>>> {
    let blocks = doc.body.get(range.clone())?;
    let mut remaining = MAX_TEXT_BYTES;
    let mut lines = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        let at = range.start + index;
        let mut source = Line {
            block: at,
            bytes: 0..0,
            text: None,
            current: None,
            hint: None,
            style: None,
            indent: 0.,
            centered: false,
            choice: Choice::Keep,
            continues_dialogue: false,
        };
        let Some(para) = block.as_para() else {
            lines.push(source);
            continue;
        };
        remaining = remaining.checked_sub(para.len())?;
        let soft = para.text.contains('\n');
        source.current = para.props.style.as_deref().and_then(Element::from_id);
        if !para.objects.is_empty()
            || para.text.contains(['\u{000c}', '\u{000e}'])
            || para.props.style.as_deref().is_some_and(|id| id.starts_with("ScriptCover"))
            || (para.text.trim().is_empty() && (para.section.is_some() || para.props.page_break_before == Some(true)))
            || (soft && (para.len() > MAX_SPLIT_BYTES || para.text.split('\n').count() > MAX_SOFT_LINES))
        {
            lines.push(source);
            continue;
        }
        let style = para.props.style.as_deref().and_then(|id| doc.styles.get(id));
        let explicit = style.filter(|_| source.current.is_none()).and_then(|style| named_role(&style.name));
        let indent = para.props.indent_left.or_else(|| style.and_then(|s| s.para.indent_left)).unwrap_or_default();
        let centered = para.props.align.or_else(|| style.and_then(|s| s.para.align)) == Some(Align::Center);
        let mut offset = 0;
        for piece in para.text.split('\n') {
            let trimmed = piece.trim();
            let leading = piece.len() - piece.trim_start().len();
            let current = if soft { None } else { source.current };
            let forced = if pasted { None } else { current }.or_else(|| fixed_role(trimmed)).or(explicit);
            let mut add = |bytes, text, hint| {
                lines.push(Line {
                    block: at,
                    bytes,
                    text: Some(text),
                    current,
                    hint,
                    style: style.map(|s| s.name.as_str()),
                    indent,
                    centered,
                    choice: Choice::Keep,
                    continues_dialogue: false,
                });
            };
            if forced.is_none()
                && let Some((name, reply)) = inline_speech(trimmed, indent, centered)
            {
                let start = offset + leading;
                let reply_start = start + trimmed.len() - reply.len();
                add(offset..start + name.len(), name, Some(Element::Character));
                add(reply_start..offset + piece.len(), reply, Some(Element::Dialogue));
            } else if forced.is_none()
                && let Some((name, direction)) = inline_direction(trimmed, indent, centered)
            {
                let start = offset + leading;
                let direction_start = start + trimmed.len() - direction.len();
                add(offset..start + name.len(), name, Some(Element::Character));
                add(direction_start..offset + piece.len(), direction, Some(Element::Parenthetical));
            } else {
                add(offset..offset + piece.len(), trimmed, forced);
            }
            if lines.len() > MAX_LINES {
                return None;
            }
            offset += piece.len() + 1;
        }
    }
    Some(lines)
}

// A plain script can omit the blank before a stage action. Use a third-person action cue
// after spoken text only when source layout supplies no distinction.
fn narrative_action(text: &str) -> bool {
    let mut words = text.split_whitespace();
    let (Some(subject), Some(verb)) = (words.next(), words.next()) else { return false };
    if subject.len() > 48 || verb.len() > 24 {
        return false;
    }
    let subject_lower = subject.to_lowercase();
    let subject = matches!(subject_lower.as_str(), "hun" | "han" | "de" | "she" | "he" | "they")
        || crate::screenplay::NAMES.iter().any(|name| name.eq_ignore_ascii_case(subject));
    subject
        && matches!(
            verb.trim_end_matches(['.', ',', '!', '?']).to_ascii_lowercase().as_str(),
            "går"
                | "åbner"
                | "nikker"
                | "lukker"
                | "tager"
                | "sætter"
                | "rejser"
                | "vender"
                | "løber"
                | "løfter"
                | "kigger"
                | "smiler"
                | "walks"
                | "opens"
                | "nods"
                | "closes"
                | "takes"
                | "sets"
                | "stands"
                | "turns"
                | "runs"
                | "lifts"
                | "looks"
                | "smiles"
        )
}

fn find_cover(prefix: &mut [Line<'_>]) {
    if prefix.len() > 14 || prefix.iter().any(|line| line.text.is_none()) {
        return;
    }
    let entries: Vec<_> = prefix.iter().enumerate().filter(|(_, line)| !line.blank()).collect();
    let Some(&(first, title)) = entries.first() else { return };
    let Some(text) = title.text else { return };
    let title_label = labeled(text, &["titel:", "title:"]);
    let title_style = title.style.is_some_and(|name| matches!(name.to_ascii_lowercase().as_str(), "title" | "titel" | "manuskripttitel"));
    if !(title_label.is_some()
        || title_style
        || title.centered
        || (text.len() <= 120 && text.split_whitespace().count() <= 12 && !text.ends_with(['.', '?', '!', ':'])))
    {
        return;
    }
    let mut assignments = vec![(first, Choice::Cover(CoverField::Title))];
    let mut author_next = false;
    let mut has_author = false;
    let mut has_version = false;
    let mut has_contact = false;
    for &(i, line) in entries.iter().skip(1) {
        let Some(text) = line.text.filter(|text| text.len() <= 160) else { return };
        let lower = text.to_lowercase();
        let role = if matches!(lower.as_str(), "skrevet af" | "written by" | "manuskript af" | "af" | "by" | "forfatter:" | "author:") && !has_author
        {
            author_next = true;
            Choice::Drop
        } else if !has_author
            && (author_next
                || labeled(text, &["skrevet af ", "written by ", "manuskript af ", "af ", "by ", "forfatter:", "author:"]).is_some()
                || line.style.is_some_and(|s| s.eq_ignore_ascii_case("author"))
                || (title.centered && line.centered && text.split_whitespace().count() <= 5 && !text.ends_with(['.', '!', '?'])))
        {
            author_next = false;
            has_author = true;
            Choice::Cover(CoverField::Author)
        } else if !has_version
            && ["version ", "version:", "kladde ", "udkast", "draft", "revision", "dato:", "date:"].iter().any(|p| lower.starts_with(p))
        {
            has_version = true;
            Choice::Cover(CoverField::Version)
        } else if !has_contact && (text.contains('@') || lower.starts_with("kontakt:") || lower.starts_with("contact:")) {
            has_contact = true;
            Choice::Cover(CoverField::Contact)
        } else {
            return;
        };
        assignments.push((i, role));
    }
    if author_next {
        return;
    }
    for line in prefix.iter_mut().filter(|line| line.blank()) {
        line.choice = Choice::Drop;
    }
    for (index, role) in assignments {
        if let Some(line) = prefix.get_mut(index) {
            line.choice = role;
        }
    }
}

fn labeled<'a>(text: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    prefixes.iter().find_map(|p| {
        text.get(..p.len())
            .filter(|start| start.eq_ignore_ascii_case(p))
            .and_then(|_| text.get(p.len()..))
            .map(str::trim_start)
            .filter(|tail| !tail.is_empty())
    })
}

fn named_role(name: &str) -> Option<Element> {
    if name.len() > 64 {
        return None;
    }
    match name.to_lowercase().as_str() {
        "scene heading" | "sceneheading" | "slugline" | "sceneoverskrift" | "scenestart" => Some(Element::Scene),
        "action" | "handling" | "regi" => Some(Element::Action),
        "character" | "speaker" | "karakter" | "taler" => Some(Element::Character),
        "dialogue" | "dialog" | "replik" => Some(Element::Dialogue),
        "parenthetical" | "parentes" | "regibemærkning" => Some(Element::Parenthetical),
        "transition" | "overgang" => Some(Element::Transition),
        "scene number" | "scenenummer" => Some(Element::SceneNumber),
        _ => None,
    }
}

fn scene_number(text: &str) -> bool {
    let text = text.trim_matches(['.', ')', '#', ':']);
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && digits <= 6 && text.get(digits..).is_some_and(|tail| tail.len() <= 2 && tail.bytes().all(|b| b.is_ascii_uppercase()))
}

fn fixed_role(text: &str) -> Option<Element> {
    if text.len() > 512 {
        return None;
    }
    let upper = text.to_uppercase();
    let heading = upper.split_once(char::is_whitespace).map_or(
        upper.as_str(),
        |(first, rest)| {
            if scene_number(first) { rest.trim_start() } else { upper.as_str() }
        },
    );
    let markers = ["INT./EXT.", "EXT./INT.", "INT/EXT.", "EXT/INT.", "INT. / EXT.", "EXT. / INT.", "I/E.", "INT.", "EXT.", "INT", "EXT"];
    if markers.iter().any(|marker| {
        heading.strip_prefix(marker).is_some_and(|rest| {
            rest.starts_with(|c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | ':'))
                && !rest.trim_matches([' ', '-', '–', '—', ':']).is_empty()
        })
    }) {
        return Some(Element::Scene);
    }
    let normalized = upper.trim_end_matches(['.', ':', ' ']);
    if matches!(
        normalized,
        "FADE IN"
            | "FADE OUT"
            | "CUT TO"
            | "SMASH CUT TO"
            | "MATCH CUT TO"
            | "DISSOLVE TO"
            | "KLIP TIL"
            | "HÅRDT KLIP TIL"
            | "TON OP"
            | "TON UD"
            | "OVERBLÆNDING TIL"
            | "SORT"
            | "SLUT"
            | "THE END"
    ) {
        return Some(Element::Transition);
    }
    if let Some(rest) = upper.strip_prefix("SCENE ") {
        if scene_number(rest.trim()) {
            return Some(Element::SceneNumber);
        }
        if rest.split_once(['–', '—', ':', '-']).is_some_and(|(n, heading)| scene_number(n.trim()) && !heading.trim().is_empty()) {
            return Some(Element::Scene);
        }
    }
    scene_number(normalized).then_some(Element::SceneNumber)
}

fn parenthetical(text: &str) -> bool {
    text.len() <= 256 && text.starts_with('(') && text.ends_with(')')
}

fn cue(text: &str, indent: f32, centered: bool) -> bool {
    if text.len() > 96 {
        return false;
    }
    let name = text.split_once(" (").filter(|(_, suffix)| suffix.ends_with(')')).map_or(text, |(name, _)| name);
    let known_name =
        name.split_whitespace().next().is_some_and(|first| crate::screenplay::NAMES.iter().any(|candidate| candidate.eq_ignore_ascii_case(first)))
            && name.split_whitespace().all(|word| word.chars().next().is_some_and(char::is_uppercase));
    (!name.chars().any(char::is_lowercase) || centered || indent >= 90. || known_name)
        && name.split_whitespace().count() <= 5
        && name.chars().any(char::is_alphabetic)
        && name.chars().all(|c| c.is_alphanumeric() || c.is_whitespace() || matches!(c, '-' | '\'' | '’' | '#'))
}

fn inline_speech(text: &str, indent: f32, centered: bool) -> Option<(&str, &str)> {
    let (name, speech) = text.split_once(':')?;
    let name = name.trim_end();
    let speech = speech.trim_start();
    if name.len() <= 16
        && matches!(
            name.to_ascii_lowercase().as_str(),
            "titel" | "title" | "forfatter" | "author" | "version" | "draft" | "dato" | "date" | "kontakt" | "contact"
        )
    {
        return None;
    }
    (!speech.is_empty() && cue(name, indent, centered) && name.split_whitespace().count() <= 3).then_some((name, speech))
}

fn inline_direction(text: &str, indent: f32, centered: bool) -> Option<(&str, &str)> {
    let (name, _) = text.split_once(" (")?;
    let direction = text.get(name.len() + 1..)?;
    if !parenthetical(direction) || !cue(name, indent, centered) {
        return None;
    }
    let qualifier = direction.to_uppercase().replace(['.', ' ', '\'', '’'], "");
    (!matches!(qualifier.as_str(), "(VO)" | "(OS)" | "(OC)" | "(CONTD)" | "(CONTINUED)" | "(FORTS)")).then_some((name, direction))
}

fn trim(para: &mut Paragraph, field: Option<CoverField>) -> Result<(), CmdError> {
    let start_text = para.text.trim_start();
    let content = match field {
        Some(CoverField::Title) => labeled(start_text, &["titel:", "title:"]).unwrap_or(start_text),
        Some(CoverField::Author) => {
            labeled(start_text, &["skrevet af ", "written by ", "manuskript af ", "af ", "by ", "forfatter:", "author:"]).unwrap_or(start_text)
        }
        _ => start_text,
    };
    let start = para.len() - content.len();
    let end = start + content.trim_end().len();
    if end < para.len() {
        para.delete(end, para.len())?;
    }
    if start > 0 {
        para.delete(0, start)?;
    }
    Ok(())
}

fn apply(para: &mut Paragraph, style: &str) {
    let p = &mut para.props;
    p.style = Some(style.into());
    p.align = None;
    p.indent_left = None;
    p.indent_right = None;
    p.indent_first = None;
    p.indent_left_chars = None;
    p.indent_right_chars = None;
    p.indent_first_chars = None;
    p.space_before = None;
    p.space_after = None;
    p.space_before_auto = None;
    p.space_after_auto = None;
    p.line_spacing = None;
    p.contextual_spacing = None;
    p.keep_next = None;
    p.keep_lines = None;
    p.widow_control = None;
    p.outline_level = None;
    let clear_font = |props: &mut CharProps| {
        props.font = None;
        props.size = None;
        props.caps = None;
    };
    clear_font(&mut para.mark);
    for run in &mut para.runs {
        clear_font(&mut run.props);
    }
    para.touch();
}

#[cfg(test)]
mod tests {
    use super::*;
    const COMMAND: &str = "script.formatImported";

    #[test]
    fn screenplay_import_converts_word_paragraphs_and_survives_save_and_undo() {
        use Element::*;
        let mut source = Document::from_text(
            "ET ANDET MANUSKRIPT\nSCENE 4\nINT. HAVN - NAT\nAlma ser ud.\nNOAH\n(hvisker)\nEr du klar?\n\nAlma nikker.\nKLIP TIL:\nEXT. KAJ - MORGEN\nDe går.",
        );
        let paragraph = source.para_mut(wordcraft_doc::StoryRef::Body, &wordcraft_doc::Path::top(6)).unwrap();
        paragraph.props.align = Some(Align::Center);
        paragraph.props.indent_left = Some(40.);
        paragraph.runs[0].props.font = Some("Arial".into());
        paragraph.runs[0].props.italic = Some(true);
        let bytes = crate::io::save_bytes("original.docx", &source).unwrap();
        let mut s = Session::new(crate::io::open_bytes("original.docx", &bytes).unwrap());
        let original = s.doc.clone();
        assert!(format_available(&s, None));
        assert!(!s.dirty);
        assert_eq!(s.run(COMMAND, &json!({})).unwrap()["formatted"], 11);
        assert_eq!(crate::screenplay::scene_starts(&s.doc).collect::<Vec<_>>(), [1, 9]);
        assert_eq!(crate::screenplay::cover_len(&s.doc), 1);
        assert_eq!(s.doc.core.title, "ET ANDET MANUSKRIPT");
        let assigned = |doc: &Document| {
            doc.body.iter().map(|block| block.as_para().and_then(|p| p.props.style.as_deref()).and_then(Element::from_id)).collect::<Vec<_>>()
        };
        assert_eq!(
            assigned(&s.doc),
            [
                None,
                Some(SceneNumber),
                Some(Scene),
                Some(Action),
                Some(Character),
                Some(Parenthetical),
                Some(Dialogue),
                Some(Action),
                Some(Transition),
                Some(Scene),
                Some(Action)
            ]
        );
        let dialogue = s.doc.para_at(&Pos::body(6, 0)).unwrap();
        assert_eq!(dialogue.text, "Er du klar?");
        assert_eq!(dialogue.props.align, None);
        assert_eq!(dialogue.props.indent_left, None);
        assert_eq!(dialogue.runs[0].props.font, None);
        assert_eq!(dialogue.runs[0].props.italic, Some(true));
        let saved = crate::io::save_bytes("formatted.docx", &s.doc).unwrap();
        assert_eq!(assigned(&crate::io::open_bytes("formatted.docx", &saved).unwrap()), assigned(&s.doc));
        assert!(!format_available(&s, None));
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc, original);
    }

    #[test]
    fn screenplay_import_analyzes_soft_lines_title_page_inline_speech_and_pacing() {
        let text = concat!(
            "Titel: Den sidste færge\n\n",
            "Skrevet af\nKim Lund\nVersion 2\n",
            "FADE IN:\n\n",
            "12A. INT./EXT. FÆRGEN – AFTEN\n\n",
            "Regnen rammer ruden.\n\n",
            "   Anna (hvisker)\n\tSkal vi tilbage?\nJeg glemte tasken.\n\n",
            "NOAH (V.O.): Den ligger her.\n\n",
            "Hun tager den.\n\nKLIP TIL\nEXT. KAJ - NAT\nAlma går."
        );
        let mut source = Document::new();
        source.body = vec![para_block(Paragraph::with_text(text, CharProps::default()))];
        let bytes = crate::io::save_bytes("soft.docx", &source).unwrap();
        let mut s = Session::new(crate::io::open_bytes("soft.docx", &bytes).unwrap());
        let before = s.doc.clone();
        assert!(format_available(&s, None));
        let result = s.run(COMMAND, &json!({})).unwrap();
        assert_eq!(result["cover"], true);
        assert_eq!(result["scenes"], 2);
        assert_eq!(result["speakers"], 2);
        assert_eq!(s.doc.core.title, "Den sidste færge");
        assert_eq!(s.doc.core.creator, "Kim Lund");
        assert_eq!(crate::screenplay::cover_len(&s.doc), 3);
        assert!(s.doc.body[2].as_para().unwrap().section.is_some());
        let lines: Vec<_> = s
            .doc
            .body
            .iter()
            .filter_map(|block| block.as_para())
            .map(|p| (p.text.as_str(), p.props.style.as_deref().and_then(Element::from_id)))
            .collect();
        assert!(lines.contains(&("FADE IN:", Some(Element::Transition))));
        assert!(lines.contains(&("KLIP TIL", Some(Element::Transition))));
        assert!(lines.contains(&("12A. INT./EXT. FÆRGEN – AFTEN", Some(Element::Scene))));
        assert!(lines.contains(&("Anna", Some(Element::Character))));
        assert!(lines.contains(&("(hvisker)", Some(Element::Parenthetical))));
        assert!(lines.contains(&("NOAH (V.O.)", Some(Element::Character))));
        assert!(lines.contains(&("Den ligger her.", Some(Element::Dialogue))));
        assert!(lines.contains(&("Hun tager den.", Some(Element::Action))));
        let first = s.doc.body.iter().filter_map(|b| b.as_para()).find(|p| p.text == "Skal vi tilbage?").unwrap();
        let second = s.doc.body.iter().filter_map(|b| b.as_para()).find(|p| p.text == "Jeg glemte tasken.").unwrap();
        assert_eq!(first.props.space_after, Some(0.));
        assert_eq!(second.props.style.as_deref(), Some(Element::Dialogue.id()));
        assert_eq!(s.doc.styles.resolve_para(&second.props).space_after, 12.);
        let saved = crate::io::save_bytes("structured.docx", &s.doc).unwrap();
        let reopened = crate::io::open_bytes("structured.docx", &saved).unwrap();
        assert_eq!(crate::screenplay::cover_len(&reopened), 3);
        assert_eq!(crate::screenplay::scene_starts(&reopened).count(), 2);
        assert_eq!(crate::screenplay::speakers(&reopened).len(), 2);
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc, before);
    }

    #[test]
    fn screenplay_import_limits_changes_to_the_pasted_range() {
        let mut s = Session::new(Document::from_text("Forord\nALMA\n(lavt)\nDet er tid.\nEksisterende afslutning."));
        let before = s.doc.clone();
        assert!(!format_available(&s, None));
        assert!(format_available(&s, Some(1..4)));
        assert!(s.run(COMMAND, &json!({"range":[1,u64::MAX]})).is_err());
        assert_eq!(s.run(COMMAND, &json!({"range":[1,4]})).unwrap()["formatted"], 3);
        assert_eq!(s.doc.body.first(), before.body.first());
        assert_eq!(s.doc.body.last(), before.body.last());
        assert!(!format_available(&s, Some(1..4)));
    }

    #[test]
    fn screenplay_import_builds_a_cover_when_pasting_a_whole_manuscript() {
        let mut s = Session::new(crate::screenplay::blank_document());
        s.run("edit.paste", &json!({"text":"SKYGGER I BYEN\nWritten by Kim Lund\n\nEXT. PARK - NIGHT\nShe walks."})).unwrap();
        let end = s.doc.body.len();
        let result = s.run(COMMAND, &json!({"range":[0,end]})).unwrap();
        assert_eq!(result["cover"], true);
        assert_eq!(s.doc.core.title, "SKYGGER I BYEN");
        assert_eq!(s.doc.core.creator, "Kim Lund");
        assert_eq!(crate::screenplay::cover_len(&s.doc), 2);
    }

    #[test]
    fn screenplay_import_ignores_ordinary_documents_and_respects_tracking() {
        let mut s = Session::new(Document::from_text("UGEPLAN\nBilerne leveres i morgen.\nAnsvarlig\nTjek temperaturen."));
        assert!(!format_available(&s, None));
        assert!(!format_available(&s, Some(0..4)));
        assert_eq!(s.run(COMMAND, &json!({})).unwrap()["formatted"], 0);
        assert!(!s.dirty);
        s.doc = Document::from_text("EXT. HAVN - NAT\nAlma nikker.");
        s.doc.settings.track_changes = true;
        assert!(!format_available(&s, None));
        assert!(s.run(COMMAND, &json!({})).is_err());
    }
}
