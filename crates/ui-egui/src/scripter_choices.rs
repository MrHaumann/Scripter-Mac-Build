use super::WordApp;
use egui::Ui;
use egui::{Context, Key};
use serde_json::json;
use wordcraft_engine::screenplay::Element;
use wordcraft_engine::screenplay::{NAMES, dictionary_cue, speakers};

#[derive(Clone, Default)]
struct Choices {
    doc: u64,
    rev: u64,
    block: usize,
    text: String,
    names: Vec<String>,
    selected: Option<usize>,
    hidden: bool,
}
fn choices(app: &WordApp, ctx: &Context) -> Option<Choices> {
    let s = &app.session;
    if !s.sel.is_collapsed() || wordcraft_engine::cmd::screenplay::current(s) != Some(Element::Action) {
        return None;
    }
    let at = &s.sel.focus;
    let line = s.doc.para_at(at)?;
    if at.off != line.len() || line.text.is_empty() || line.len() > 128 {
        return None;
    }
    let id = egui::Id::unique("scripter_cues");
    if let Some(old) = ctx.data(|d| d.get_temp::<Choices>(id))
        && old.doc == s.document_id()
        && old.rev == s.rev()
        && old.block == at.path.last()
        && old.text == line.text
    {
        return Some(old);
    }
    if !line.text.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '\'' | '’')) {
        return None;
    }
    let prefix = line.text.to_uppercase();
    let mut list = std::collections::BTreeSet::new();
    for name in speakers(&s.doc).into_iter().chain(s.prefs.screenplay_names.iter().cloned()).chain(NAMES.iter().map(|n| n.to_uppercase())) {
        if name.starts_with(&prefix) {
            list.insert(name);
        }
    }
    if dictionary_cue(&prefix.to_lowercase()) {
        list.insert(prefix.clone());
    }
    let names: Vec<_> = list.into_iter().take(8).collect();
    let selected = names.iter().position(|n| n == &prefix);
    let result = Choices { doc: s.document_id(), rev: s.rev(), block: at.path.last(), text: line.text.clone(), names, selected, hidden: false };
    ctx.data_mut(|d| d.insert_temp(id, result.clone()));
    Some(result)
}

pub(super) fn hint(app: &WordApp, ui: &mut Ui) {
    if let Some(c) = choices(app, ui.ctx())
        && !c.hidden
        && !c.names.is_empty()
    {
        let labels = c.names.iter().enumerate().map(|(i, n)| if Some(i) == c.selected { format!("[{n}]") } else { n.clone() }).collect::<Vec<_>>();
        ui.label(format!("{}   ↑ ↓ vælg · Enter/Tab · Esc", labels.join("  ")));
    }
}
pub(crate) fn handle(app: &mut WordApp, ctx: &Context, event: &egui::Event) -> bool {
    let egui::Event::Key { key, modifiers, pressed: true, .. } = event else { return false };
    if !modifiers.is_none() || !matches!(key, Key::ArrowUp | Key::ArrowDown | Key::Enter | Key::Tab | Key::Escape) {
        return false;
    }
    let Some(mut c) = choices(app, ctx) else { return false };
    if c.names.is_empty() {
        return false;
    }
    if c.hidden {
        return *key == Key::Enter && app.run("script.keepAction", json!({})).is_ok();
    }
    match key {
        Key::Escape => c.hidden = true,
        Key::ArrowDown => c.selected = Some(c.selected.map_or(0, |i| (i + 1) % c.names.len())),
        Key::ArrowUp => c.selected = Some(c.selected.unwrap_or(0).checked_sub(1).unwrap_or(c.names.len() - 1)),
        Key::Enter | Key::Tab => {
            let Some(name) = c.selected.and_then(|i| c.names.get(i)) else { return false };
            if name.eq_ignore_ascii_case(&c.text) || name == &c.text.to_uppercase() {
                return false;
            }
            return app.run("script.acceptCue", json!({"name":name})).is_ok();
        }
        _ => return false,
    }
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scripter_cues"), c));
    true
}
