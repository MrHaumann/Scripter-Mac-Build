//! Completions from scene headings already present in the active screenplay.

use super::WordApp;
use egui::{Context, Id, Key};
use serde_json::json;
use std::collections::BTreeSet;
use wordcraft_doc::{Block, StoryRef};
use wordcraft_engine::screenplay::Element;

const MAX_CHOICES: usize = 5;
const MAX_HEADING_BYTES: usize = 512;

#[derive(Clone)]
struct Choices {
    document: u64,
    revision: u64,
    block: usize,
    headings: Vec<String>,
    selected: Option<usize>,
    hidden: bool,
}

fn choices_id() -> Id {
    Id::unique("scripter_scene_choices")
}

fn choices(app: &WordApp, ctx: &Context) -> Option<Choices> {
    let session = &app.session;
    let at = &session.sel.focus;
    if !session.sel.is_collapsed() || at.story != StoryRef::Body || at.path.cell().is_some() {
        return None;
    }
    let para = session.doc.para_at(at)?;
    if para.props.style.as_deref() != Some(Element::Scene.id())
        || at.off != para.len()
        || para.text.trim().is_empty()
        || para.len() >= MAX_HEADING_BYTES
        || !para.objects.is_empty()
    {
        return None;
    }
    let document = session.document_id();
    let revision = session.rev();
    let block = at.path.last();
    if let Some(old) = ctx.data(|d| d.get_temp::<Choices>(choices_id()))
        && (old.document, old.revision, old.block) == (document, revision, block)
    {
        return Some(old);
    }

    let prefix = para.text.to_uppercase();
    let mut headings = BTreeSet::new();
    headings.extend(
        session
            .prefs
            .screenplay_places
            .iter()
            .filter(|heading| heading.len() > prefix.len() && heading.starts_with(&prefix))
            .take(MAX_CHOICES)
            .cloned(),
    );

    for (index, entry) in session.doc.body.iter().enumerate() {
        let Block::Para(candidate) = entry.as_ref() else { continue };
        if index == block
            || candidate.props.style.as_deref() != Some(Element::Scene.id())
            || candidate.len() > MAX_HEADING_BYTES
            || !candidate.objects.is_empty()
            || candidate.text.chars().any(char::is_control)
        {
            continue;
        }
        let heading = candidate.text.trim().to_uppercase();
        if heading.len() > prefix.len() && heading.len() <= MAX_HEADING_BYTES && heading.starts_with(&prefix) {
            headings.insert(heading);
            if headings.len() >= MAX_CHOICES {
                break;
            }
        }
    }
    let result = Choices { document, revision, block, headings: headings.into_iter().take(MAX_CHOICES).collect(), selected: None, hidden: false };
    ctx.data_mut(|d| d.insert_temp(choices_id(), result.clone()));
    Some(result)
}

pub(crate) fn handle(app: &mut WordApp, ctx: &Context, event: &egui::Event) -> bool {
    let egui::Event::Key { key, modifiers, pressed: true, .. } = event else { return false };
    if !modifiers.is_none() || !matches!(key, Key::ArrowUp | Key::ArrowDown | Key::Enter | Key::Tab | Key::Escape) {
        return false;
    }
    let Some(mut list) = choices(app, ctx) else { return false };
    let len = list.headings.len();
    if list.hidden || len == 0 {
        return false;
    }
    match key {
        Key::Escape => list.hidden = true,
        Key::ArrowDown => list.selected = Some(list.selected.map_or(0, |i| (i + 1) % len)),
        Key::ArrowUp => list.selected = Some(list.selected.and_then(|i| i.checked_sub(1)).unwrap_or(len - 1)),
        Key::Tab | Key::Enter => {
            let selected = if *key == Key::Tab { Some(list.selected.unwrap_or(0)) } else { list.selected };
            let Some(heading) = selected.and_then(|i| list.headings.get(i)) else { return false };
            if app.run("script.completeScene", json!({"heading":heading,"advance":*key==Key::Enter})).is_ok() {
                if let Some(mut completed) = choices(app, ctx) {
                    completed.hidden = true;
                    ctx.data_mut(|d| d.insert_temp(choices_id(), completed));
                }
                return true;
            }
            return false;
        }
        _ => return false,
    }
    ctx.data_mut(|d| d.insert_temp(choices_id(), list));
    true
}

fn list_height(list: &Choices) -> f32 {
    38. + 22. * list.headings.len() as f32
}

pub(crate) fn scroll_padding(app: &WordApp, ctx: &Context) -> f32 {
    choices(app, ctx).filter(|list| !list.hidden && !list.headings.is_empty()).map_or(60., |list| list_height(&list) + 8.)
}

pub(super) fn show(app: &mut WordApp, ctx: &Context) {
    if !app.canvas.focused || egui::Popup::is_any_open(ctx) {
        return;
    }
    let Some(list) = choices(app, ctx).filter(|list| !list.hidden && !list.headings.is_empty()) else { return };
    let Some(view) = app.canvas.canvas_rect else { return };
    let Some((caret, height)) = crate::canvas::caret_screen(app) else { return };
    if !view.contains(caret) {
        return;
    }
    let width = 300.0_f32.min(view.width());
    let below = caret.y + height + 3.;
    let estimated_height = list_height(&list);
    let y = if below + estimated_height <= view.bottom() { below } else { (caret.y - estimated_height).max(view.top()) };
    let x = caret.x.min(view.right() - width).max(view.left());
    let tokens = crate::theme::Tokens::get(ctx);
    egui::Area::new(choices_id().with("popup")).fixed_pos(egui::pos2(x, y)).order(egui::Order::Foreground).interactable(false).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width((width - 16.).max(0.));
            for (index, heading) in list.headings.iter().enumerate() {
                let text = egui::RichText::new(heading).color(tokens.text);
                if list.selected == Some(index) {
                    egui::Frame::NONE.fill(tokens.selection).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add(egui::Label::new(text.strong()).truncate());
                    });
                } else {
                    ui.add(egui::Label::new(text).truncate());
                }
            }
            ui.weak("↑ ↓ vælg  ·  Tab udfyld  ·  Enter fortsæt  ·  Esc skjul");
        });
    });
}
