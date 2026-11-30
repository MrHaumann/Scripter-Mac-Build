//! A screenplay workspace over the existing document canvas and command system.

use egui::{RichText, Stroke, Ui};
use serde_json::json;
use wordcraft_doc::{Block, Pos};
use wordcraft_engine::screenplay::Element;

use crate::WordApp;
use crate::theme::Tokens;

#[path = "scripter_panels.rs"]
pub(crate) mod panels;

#[path = "scripter_choices.rs"]
pub(crate) mod choices;

#[path = "scripter_previews.rs"]
mod previews;
#[path = "scripter_scene_choices.rs"]
pub(crate) mod scene_choices;

#[derive(Clone)]
pub(crate) struct Scene {
    block: usize,
    title: String,
    preview: String,
}

// An imported document must not allocate an unbounded list of UI cards on every frame.
const MAX_OUTLINE_SCENES: usize = 2_000;

fn scenes(app: &WordApp) -> Vec<Scene> {
    let mut scenes: Vec<Scene> = Vec::new();
    let mut numbered = false;
    for (block, node) in app.session.doc.body.iter().enumerate() {
        let Block::Para(para) = node.as_ref() else { continue };
        let kind = para.props.style.as_deref().and_then(Element::from_id);
        if kind == Some(Element::SceneNumber) || (!numbered && kind == Some(Element::Scene)) {
            numbered |= kind == Some(Element::SceneNumber);
            if scenes.len() >= MAX_OUTLINE_SCENES {
                break;
            }
            scenes.push(Scene {
                block,
                title: if para.text.is_empty() { "Ny scene".into() } else { para.text.chars().take(100).collect::<String>().to_uppercase() },
                preview: String::new(),
            });
        } else if numbered && kind == Some(Element::Scene) {
            if let Some(scene) = scenes.last_mut()
                && scene.preview.len() < 300
            {
                if !scene.preview.is_empty() {
                    scene.preview.push('\n');
                }
                scene.preview.extend(para.text.chars().take(80).flat_map(char::to_uppercase));
            }
        } else if let Some(scene) = scenes.last_mut()
            && scene.preview.is_empty()
            && para.props.style.as_deref() == Some(Element::Action.id())
        {
            scene.preview = para.text.chars().take(70).collect();
        }
    }
    scenes
}

fn navigate(app: &mut WordApp, block: usize) {
    let _ = app.run("caret.set", json!({"pos": Pos::body(block, 0)}));
    app.canvas.want_focus = true;
}

fn command(ui: &mut Ui, app: &mut WordApp, label: &str, id: &str) {
    let enabled = crate::widgets::enabled(app, id)
        && match id {
            "edit.undo" => app.session.can_undo(),
            "edit.redo" => app.session.can_redo(),
            _ => true,
        };
    if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
        let _ = app.run(id, json!({}));
    }
}

/// Top bars, scene list and writing guide. The caller draws the existing page canvas afterward.
pub fn show(app: &mut WordApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let current = wordcraft_engine::cmd::screenplay::current(&app.session);

    egui::Panel::top("scripter_header").exact_size(48.).frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin::symmetric(16, 6))).show(
        ui,
        |ui| {
            ui.horizontal_centered(|ui| {
                if app.integrated_titlebar {
                    ui.add_space(app.mac_titlebar.content_left);
                }
                brand_mark(ui);
                ui.label(RichText::new("Scripter").size(17.).strong().color(t.text));
                ui.add_space(8.);
                ui.separator();
                if ui.available_width() > 410. {
                    let title = app.title_stem();
                    let visible: String = title.chars().take(38).collect();
                    let title = ui.add(egui::Label::new(RichText::new(visible).strong()).sense(egui::Sense::drag())).on_hover_text(title);
                    crate::chrome::note_title_drag(ui.ctx(), title.rect);
                    if title.drag_started() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    if app.session.dirty {
                        ui.label(RichText::new("• Ikke gemt").small().color(t.text_dim));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(crate::widgets::enabled(app, "file.exportPdf"), primary("Eksportér PDF", &t)).clicked() {
                        let _ = app.run("file.exportPdf", json!({}));
                    }
                    command(ui, app, "Gem", "file.save");
                });
            });
        },
    );
    egui::Panel::top("scripter_tools")
        .exact_size(42.)
        .frame(egui::Frame::NONE.fill(t.ribbon).inner_margin(egui::Margin::symmetric(16, 5)).stroke(Stroke::new(1., t.border)))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                if ui.add(primary("Fil", &t).min_size(egui::vec2(58., 29.))).on_hover_text("Nyt, åbn, gem, udskriv og eksportér").clicked() {
                    app.script_panel = None;
                    let _ = app.run("ui.backstage", json!({"value":true,"page":"scripterFile"}));
                }
                ui.add_space(7.);
                panels::toolbar(app, ui);
            });
        });

    egui::Panel::bottom("scripter_status")
        .exact_size(30.0)
        .frame(egui::Frame::NONE.fill(t.panel).inner_margin(egui::Margin::symmetric(16, 4)).stroke(Stroke::new(1.0, t.border)))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new(current.map_or("Manuskript", Element::label)).small().color(t.text_dim));
                choices::hint(app, ui);
                if let Some((message, _)) = &app.status_msg {
                    ui.separator();
                    ui.label(RichText::new(message).small());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut percent = app.session.view.zoom * 100.0;
                    if ui.add(egui::Slider::new(&mut percent, 50.0..=150.0).suffix(" %").show_value(true)).changed() {
                        let _ = app.run("view.zoom", json!({"value": percent}));
                    }
                    if ui.small_button("Tilpas side").clicked() {
                        let _ = app.run("view.zoom", json!({"value": "pageWidth"}));
                    }
                });
            });
        });
}

pub(crate) fn canvas_tools(app: &mut WordApp, ctx: &egui::Context) {
    if app.modal_open() {
        return;
    }
    scene_choices::show(app, ctx);
    if wordcraft_engine::screenplay::cover_len(&app.session.doc) == 0 {
        return;
    }
    let (Some(page), Some(view)) = (app.canvas.page_rects.first().copied(), app.canvas.canvas_rect) else { return };
    if page.top() < view.top() - 24. || page.top() >= view.bottom() - 45. || !page.intersects(view) {
        return;
    }
    let position = egui::pos2((page.right() + 10.).min(view.right() - 130.).max(view.left()), page.top().max(view.top()) + 6.);
    egui::Area::new(egui::Id::unique("scripter_edit_cover")).fixed_pos(position).order(egui::Order::Foreground).show(ctx, |ui| {
        if ui.button("Redigér forside").on_hover_text("Redigér titel og forfatter · Alt+1").clicked() {
            panels::open_cover(app, ctx);
        }
    });
}

pub(crate) fn brand_mark(ui: &mut Ui) {
    let id = egui::Id::unique("scripter_brand_logo");
    let cached = ui.data_mut(|data| data.get_temp::<egui::TextureHandle>(id));
    let texture = cached.or_else(|| {
        let pixels = image::load_from_memory(include_bytes!("../../../assets/app-icon/scripter.png")).ok()?.into_rgba8();
        let size = [pixels.width() as usize, pixels.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_raw());
        let texture = ui.ctx().load_texture("Scripter", color, egui::TextureOptions::LINEAR);
        ui.data_mut(|data| data.insert_temp(id, texture.clone()));
        Some(texture)
    });
    if let Some(texture) = texture {
        ui.image((texture.id(), egui::vec2(36., 36.)));
    }
}

fn primary(label: &str, t: &Tokens) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label.to_owned()).strong().color(t.on_accent)).fill(t.accent).corner_radius(8.).min_size(egui::vec2(100., 31.))
}

/// Start without opening a manuscript.
pub(crate) fn home(app: &mut WordApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.canvas).inner_margin(32)).show(ui, |ui| {
        let inset = ((ui.available_width() - 820.) / 2.).max(0.);
        ui.add_space((ui.available_height() * 0.08).min(64.));
        ui.horizontal_top(|ui| {
            ui.add_space(inset);
            ui.vertical(|ui| {
                ui.set_max_width(820.);
                egui::ScrollArea::vertical().show(ui, |ui| library(app, ui, true));
            });
        });
    });
}

/// Shared manuscript library for startup and the File page.
pub(crate) fn library(app: &mut WordApp, ui: &mut Ui, startup: bool) {
    let t = Tokens::get(ui.ctx());
    let repair_id = egui::Id::unique("script_relocate");
    let mut repair = ui.data(|d| d.get_temp::<(String, String, String)>(repair_id));
    let mut open = None;
    let mut thumbnails = previews::take(ui.ctx());
    let width = ui.available_width().min(820.);
    ui.set_max_width(width);
    ui.horizontal(|ui| {
        brand_mark(ui);
        ui.label(RichText::new("Manuskripter").size(36.).strong().color(t.accent_text));
    });
    ui.add_space(17.);
    if !startup && app.has_document() {
        let current = app.title_stem();
        egui::Frame::NONE.fill(t.panel).corner_radius(12.).stroke(Stroke::new(1., t.border)).inner_margin(17).show(ui, |ui| {
            ui.set_min_width((width - 36.).max(10.));
            ui.label(RichText::new("Aktuelt manuskript").small().color(t.text_dim));
            ui.label(RichText::new(current).size(21.).strong());
            ui.add_space(7.);
            ui.horizontal_wrapped(|ui| {
                if ui.add(primary("Tilbage til manuskript", &t)).clicked() {
                    app.ui.backstage = false;
                    app.canvas.want_focus = true;
                }
                command(ui, app, "Gem", "file.save");
                command(ui, app, "Eksportér PDF", "file.exportPdf");
            });
        });
        ui.add_space(18.);
    }
    let first = app.ui.recent.first().cloned();
    let enter = startup
        && repair.is_none()
        && ui.memory(|m| m.focused().is_none())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    ui.horizontal_wrapped(|ui| {
        if startup && first.is_some() && (ui.add(primary("Fortsæt hvor du slap", &t)).clicked() || enter) {
            open = first.clone();
        }
        if ui
            .add(if first.is_none() {
                primary("Nyt tomt manuskript", &t)
            } else {
                egui::Button::new("Nyt tomt manuskript").min_size(egui::vec2(140., 34.))
            })
            .clicked()
            || (enter && first.is_none())
        {
            if app.run("file.new", json!({"template":"screenplay"})).is_ok_and(|result| result.get("pending").is_none()) {
                app.ui.backstage = false;
                app.canvas.want_focus = true;
            }
        }
        if ui.add(egui::Button::new("Åbn fil…").min_size(egui::vec2(100., 34.))).clicked() {
            let _ = app.run("ui.openFileDialog", json!({}));
        }
    });
    ui.add_space(26.);
    ui.heading("Seneste dokumenter");
    if app.ui.recent.is_empty() {
        ui.label("Dine gemte manuskripter vises her, når du har arbejdet på dem.");
    }
    ui.add_space(8.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(14., 14.);
        let card_width = if width >= 630. { (width - 46.) / 4. } else { ((width - 16.) / 2.).clamp(120., 192.) };
        for (index, path) in app.ui.recent.iter().enumerate() {
            let name = std::path::Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or(path);
            let date = app
                .ui
                .script_places
                .get(path)
                .and_then(|p| chrono::DateTime::from_timestamp(p.2, 0))
                .map(|date| date.with_timezone(&chrono::Local).format("%d.%m.%Y").to_string());
            if previews::card(ui, &mut thumbnails, path, name, date.as_deref(), card_width, index) {
                open = Some(path.clone());
            }
        }
    });
    if let Some((old, path, error)) = &mut repair {
        ui.separator();
        ui.label(error.as_str());
        ui.label("Ny filplacering");
        if ui.button("Find filen…").clicked() {
            let _ = app.ask_file(
                crate::FileDialogRequest::Open { purpose: "document".into() },
                crate::file_dialogs::AfterPick::RelocateManuscript { old: old.clone() },
            );
        }
        ui.text_edit_singleline(path);
        if ui.button("Åbn og opdater genvejen").clicked() {
            match crate::backstage::open_recent(app, path.trim()) {
                Ok(()) => {
                    let place = app.ui.script_places.remove(old);
                    app.ui.recent.retain(|p| p != old || p == path.trim());
                    restore_place(app, place);
                    repair = None;
                }
                Err(e) => *error = e,
            }
        }
    }
    previews::keep(ui.ctx(), thumbnails);
    if let Some(path) = open {
        let place = app.ui.script_places.get(&path).cloned();
        match crate::backstage::open_recent(app, &path) {
            Ok(()) => restore_place(app, place),
            Err(e) => repair = Some((path.clone(), path, e)),
        }
    }
    ui.data_mut(|d| {
        if let Some(r) = repair {
            d.insert_temp(repair_id, r);
        } else {
            d.remove::<(String, String, String)>(repair_id);
        }
    });
}

pub(crate) fn restore_place(app: &mut WordApp, place: Option<(Pos, f32, i64)>) {
    if let Some((pos, zoom, _)) = place {
        let _ = app.run("view.zoom", json!({"value":zoom*100.}));
        let _ = app.run("caret.set", json!({"pos":pos}));
        app.canvas.scroll_to_caret = true;
    }
    app.canvas.want_focus = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use wordcraft_engine::Session;

    #[test]
    fn outline_uses_semantic_scene_styles_and_the_following_action() {
        let app = WordApp::new(Session::new(wordcraft_engine::screenplay::sample_document()), crate::Services::default());
        let list = scenes(&app);
        assert_eq!(list.len(), 3);
        assert_eq!(list.first().unwrap().title, "EXT. FÆRGELEJE - AFTEN");
        assert!(list.first().unwrap().preview.starts_with("Regnen"));
        assert!(list.windows(2).all(|pair| pair.first().unwrap().block < pair.get(1).unwrap().block));
    }

    #[test]
    fn numbered_scene_groups_two_locations() {
        let mut s = Session::new(wordcraft_engine::screenplay::blank_document());
        s.run("text.insert", &json!({"text":"scene 4\next. skov - aften\nAnna venter.\nint. hus - nat\nscene 5","paragraphs":true})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        let app = WordApp::new(s, crate::Services::default());
        let list = scenes(&app);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].title, "SCENE 4");
        assert!(list[0].preview.contains("EXT. SKOV - AFTEN"));
        assert!(list[0].preview.contains("INT. HUS - NAT"));
    }

    #[test]
    fn ordinary_uppercase_text_is_not_mistaken_for_a_scene() {
        let app = WordApp::new(Session::new(wordcraft_doc::Document::from_text("EXT. HAVN - NAT")), crate::Services::default());
        assert!(scenes(&app).is_empty());
    }
}
