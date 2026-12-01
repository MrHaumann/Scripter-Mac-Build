use super::{Scene, WordApp, navigate, scenes};
use egui::Ui;
use egui::{Context, Key, Modifiers};
use serde_json::json;
use wordcraft_doc::Block;
use wordcraft_engine::screenplay::Element;
use wordcraft_engine::screenplay::{Preset, bold_speakers, cover_len, speakers};

pub(crate) enum Panel {
    Cover([String; 4], f32, f32, String),
    Format(Preset, String, Element),
    Cast,
    Jump(String),
    Help(String),
    Theme,
}

impl Panel {
    fn tab(&self) -> u8 {
        match self {
            Self::Cover(..) => 1,
            Self::Format(..) => 2,
            Self::Cast => 3,
            Self::Jump(..) => 4,
            Self::Help(..) => 5,
            Self::Theme => 6,
        }
    }
}

fn cover_fields(app: &WordApp) -> [String; 4] {
    let mut fields: [String; 4] = Default::default();
    for block in app.session.doc.body.iter().take(cover_len(&app.session.doc)) {
        let Block::Para(p) = block.as_ref() else { continue };
        for (idx, id) in ["ScriptCovertitle", "ScriptCoverauthor", "ScriptCoverversion", "ScriptCovercontact"].iter().enumerate() {
            if p.props.style.as_deref() == Some(*id)
                && let Some(field) = fields.get_mut(idx)
            {
                field.clone_from(&p.text)
            }
        }
    }
    fields
}

fn measure(ui: &mut Ui, label: &str, n: &mut f32, cm: bool) {
    let factor = if cm { 72. / 2.54 } else { 1. };
    let mut shown = *n / factor;
    ui.horizontal(|ui| {
        ui.label(label);
        if ui.add(egui::DragValue::new(&mut shown).speed(0.1).suffix(if cm { " cm" } else { " pt" })).changed() {
            *n = shown * factor;
        }
    });
}

fn format_panel(app: &mut WordApp, ui: &mut Ui, format: &mut Preset, name: &mut String, elem: &mut Element) -> bool {
    let mut bold = bold_speakers(&app.session.doc);
    let has_speaker_style = app.session.doc.styles.get(Element::Character.id()).is_some();
    let quick_format = ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_label("Linjetype").selected_text(elem.label()).show_ui(ui, |ui| {
            for e in Element::ALL {
                ui.selectable_value(elem, e, e.label());
            }
        });
        let change_line = crate::widgets::icon_text_button(ui, "styles", "Skift typen på denne linje", crate::theme::regular(12.5)).clicked();
        ui.separator();
        if ui
            .add_enabled(has_speaker_style, egui::Checkbox::new(&mut bold, "Fed skrift på talernavne"))
            .on_hover_text("Gælder talernavnene over replikker i hele manuskriptet.")
            .changed()
        {
            let _ = app.run("script.boldSpeakers", json!({"value":bold}));
        }
        change_line
    });
    if quick_format.inner && app.run("script.element", json!({"element":elem.id()})).is_ok() {
        return true;
    }
    if let Some(e) = format.elements.get_mut(elem.id()) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Skrift");
            ui.add(egui::TextEdit::singleline(&mut e.font).desired_width(115.));
            measure(ui, "Størrelse", &mut e.size, false);
            measure(ui, "Linjeafstand", &mut e.line, false);
        });
        ui.horizontal_wrapped(|ui| {
            measure(ui, "Indryk fra venstre", &mut e.left, true);
            measure(ui, "Fra højre", &mut e.right, true);
            measure(ui, "Afstand efter", &mut e.after, false);
        });
    }
    ui.separator();
    egui::CollapsingHeader::new("Sideopsætning og presets").show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label("Papir");
            for (label, width, height) in [("A4", 595.28, 841.89), ("Letter", 612., 792.)] {
                if ui.selectable_label((format.width - width).abs() < 0.1 && (format.height - height).abs() < 0.1, label).clicked() {
                    format.width = width;
                    format.height = height;
                }
            }
        });
        egui::ComboBox::from_label("Hent preset").selected_text(if name.is_empty() { "Vælg…" } else { name.as_str() }).show_ui(ui, |ui| {
            for (label, preset) in &app.session.prefs.screenplay_presets {
                if ui.selectable_label(label == name, label).clicked() {
                    *format = preset.clone();
                    name.clone_from(label)
                }
            }
        });
        ui.horizontal(|ui| {
            measure(ui, "Bredde", &mut format.width, true);
            measure(ui, "Højde", &mut format.height, true);
        });
        ui.horizontal(|ui| {
            measure(ui, "Venstre margen", &mut format.left, true);
            measure(ui, "Højre margen", &mut format.right, true);
        });
        ui.horizontal(|ui| {
            measure(ui, "Top", &mut format.top, true);
            measure(ui, "Bund", &mut format.bottom, true);
        });
        ui.horizontal(|ui| {
            ui.label("Presetnavn");
            ui.text_edit_singleline(name);
        });
        if ui.add_enabled(!name.trim().is_empty() && format.valid(), egui::Button::new("Gem som preset")).clicked() {
            let _ = app.run("script.preset", json!({"format":format,"saveAs":name}));
        }
    });
    ui.add_enabled(format.valid(), egui::Button::new("Anvend formatering på manuskriptet")).clicked()
        && app.run("script.preset", json!({"format":format})).is_ok()
}

/// Render only the cover draft, using the same layout as PDF. Keep one texture as the fields change.
fn cover_preview(app: &WordApp, ui: &mut Ui, fields: &[String; 4], size: f32, top: f32, align: &str) {
    let sec = &app.session.doc.last_section;
    let width = 100.;
    let h = (width * sec.page_h / sec.page_w.max(1.)).clamp(80., 460.);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, h), egui::Sense::hover());
    ui.painter().rect_filled(rect, 1., egui::Color32::WHITE);
    let [title, author, version, contact] = fields;
    if title.trim().is_empty() {
        return;
    }
    let params = json!({"title":title,"author":author,"version":version,"contact":contact,"size":size,"top":top,"align":align});
    let fingerprint = (app.session.document_id(), app.session.rev(), params.to_string(), ui.ctx().pixels_per_point().to_bits());
    let id = egui::Id::unique("scripter_cover_preview");
    type Cache = ((u64, u64, String, u32), egui::TextureHandle);
    let cached = ui.data(|d| d.get_temp::<Cache>(id));
    let texture = if let Some((key, tex)) = cached
        && key == fingerprint
    {
        tex
    } else {
        let mut doc = wordcraft_engine::screenplay::blank_document();
        doc.last_section = sec.clone();
        doc.styles = app.session.doc.styles.clone();
        let mut draft = wordcraft_engine::Session::new(doc);
        if draft.run("script.cover", &params).is_err() {
            return;
        }
        let layout = draft.export_layout();
        let Some(page) = layout.pages.first() else { return };
        let scale = (width * ui.ctx().pixels_per_point() / page.w.max(1.)).min(900. / page.h.max(page.w).max(1.));
        let img = wordcraft_render::render_page(&draft.doc, page, scale, &crate::canvas::screen_render_options());
        let tex = ui.ctx().load_texture(
            "Forside",
            egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.to_straight()),
            egui::TextureOptions::LINEAR,
        );
        ui.data_mut(|d| d.insert_temp(id, (fingerprint, tex.clone())));
        tex
    };
    ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)), egui::Color32::WHITE);
}

fn shortcut(ctx: &Context, key: Key) -> bool {
    ctx.input_mut(|i| i.consume_key(Modifiers::ALT, key))
}

pub(super) fn toolbar(app: &mut WordApp, ui: &mut Ui) -> bool {
    let ctx = ui.ctx().clone();
    let doc = app.session.document_id();
    let mut panel = app.script_panel.take().and_then(|(owner, panel)| (owner == doc).then_some(panel));
    let mut opened = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("scripter_cover_focus"))).unwrap_or(false);
    for (label, hint, key) in [
        ("Forside", "Redigér titel og forfatter", 1),
        ("Format", "Linjetyper, sideopsætning og presets", 2),
        ("Talere", "Se manuskriptets talere", 3),
        ("Scener", "Søg i oversigten og gå til en scene", 4),
        ("Hjælp", "Find hjælp og genveje", 5),
    ] {
        let response = ui.add(egui::Button::new(label).frame(false).min_size(egui::vec2(57., 28.)));
        let clicked = response.clicked();
        if panel.as_ref().is_some_and(|panel| panel.tab() == key) {
            let bottom = response.rect.bottom() - 1.;
            ui.painter().hline(response.rect.x_range(), bottom, egui::Stroke::new(2., crate::theme::Tokens::get(&ctx).accent));
        }
        response.on_hover_text(format!("{hint} · Alt+{key}"));
        if clicked {
            panel = if panel.as_ref().is_some_and(|panel| panel.tab() == key) { None } else { Some(open_panel(app, key)) };
            opened = true;
        }
    }
    ui.menu_button(if app.session.doc.settings.track_changes { "Revision •" } else { "Revision" }, |ui| {
        if ui.add_enabled(crate::widgets::enabled(app, "script.assignSceneNumbers"), egui::Button::new("Tildel faste scenenumre")).clicked() {
            if let Ok(result) = app.run("script.assignSceneNumbers", json!({})) {
                if result["assigned"].as_u64().unwrap_or(0) == 0 {
                    app.status("Ingen unummererede scener fundet.");
                }
                app.canvas.want_focus = true;
            }
            ui.close();
        }
        let mut tracking = app.session.doc.settings.track_changes;
        if ui.checkbox(&mut tracking, "Registrer ændringer").changed()
            && app.run("review.trackChanges", json!({"value":tracking})).is_ok()
            && tracking
        {
            let _ = app.run("review.markup", json!({"value":"allMarkup"}));
        }
        let export = ui.add_enabled(!app.session.doc.revisions.is_empty(), egui::Button::new("Eksportér ændrede sider…"));
        if export.on_disabled_hover_text("Registrer en ændring i manuskriptet først.").clicked() {
            let name = format!("{} - ændrede sider.pdf", app.title_stem());
            let _ = app.ask_file(
                crate::FileDialogRequest::Save { name, dir: None },
                crate::file_dialogs::AfterPick::PrintPdf { settings: json!({"changedOnly":true}) },
            );
            ui.close();
        }
    });
    ui.menu_button("Visning", |ui| {
        if ui.button("Udseende  ·  Alt+6").clicked() {
            panel = Some(Panel::Theme);
            opened = true;
            ui.close();
        }
        super::command(ui, app, "Fokus", "view.focus");
    });
    if crate::widgets::icon_text_button(ui, "find", "Søg", crate::theme::regular(12.5)).on_hover_text("Find tekst i manuskriptet").clicked() {
        app.script_panel = None;
        let _ = app.run("edit.find", json!({}));
        return true;
    }
    if !opened {
        for (key, n) in [(Key::Num1, 1), (Key::Num2, 2), (Key::Num3, 3), (Key::Num4, 4), (Key::Num5, 5), (Key::Num6, 6)] {
            if shortcut(&ctx, key) {
                panel = Some(open_panel(app, n));
                opened = true;
                break;
            }
        }
    }
    if panel.is_none() && opened {
        app.canvas.want_focus = true;
    }
    app.script_panel = panel.map(|panel| (doc, panel));
    opened
}

fn scene_browser(app: &mut WordApp, ui: &mut Ui, scenes: &[Scene], search: &mut String, sidebar: bool) -> bool {
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(search).desired_width(160.).hint_text("Find en scene"));
        for (side, label) in [(false, "Topbjælke"), (true, "Sidepanel")] {
            if ui.selectable_label(sidebar == side, label).clicked() {
                let _ = app.run("ui.sceneSidebar", json!({"value":side}));
            }
        }
        if app.session.undo_label() == Some("Flyt scene") && ui.button("Fortryd flytning").clicked() {
            let _ = app.run("edit.undo", json!({}));
        }
    });
    if scenes.is_empty() {
        ui.weak("Skriv en sceneoverskrift for at føje den til oversigten.");
        return false;
    }
    let query = search.trim().to_lowercase();
    let caret = app.session.sel.focus.path.0.first().copied().unwrap_or(0) as usize;
    let selected = scenes.iter().rposition(|scene| scene.block <= caret);
    let mut go_to = None;
    let mut move_to = None;
    let can_move = crate::widgets::enabled(app, "script.moveScene");
    let mut cards = |ui: &mut Ui| {
        let mut found = false;
        let width = if sidebar { ui.available_width() } else { 216. };
        for (index, scene) in scenes.iter().enumerate() {
            if !query.is_empty() && !scene.title.to_lowercase().contains(&query) && !scene.preview.to_lowercase().contains(&query) {
                continue;
            }
            found = true;
            ui.push_id(scene.block, |ui| {
                ui.group(|ui| {
                    ui.allocate_ui_with_layout(egui::vec2(width - 16., 0.), egui::Layout::top_down(egui::Align::Min), |ui| {
                        if ui
                            .add(egui::Button::new(&scene.title).selected(selected == Some(index)).wrap_mode(egui::TextWrapMode::Truncate))
                            .on_hover_text(&scene.title)
                            .clicked()
                        {
                            go_to = Some(scene.block);
                        }
                        if !scene.preview.is_empty() {
                            ui.add(egui::Label::new(egui::RichText::new(&scene.preview).weak()).truncate()).on_hover_text(&scene.preview);
                        }
                        ui.horizontal(|ui| {
                            for (label, direction, possible) in [("↑ Op", "up", index > 0), ("↓ Ned", "down", index + 1 < scenes.len())] {
                                if ui.add_enabled(can_move && possible, egui::Button::new(label)).clicked() {
                                    move_to = Some((scene.block, direction));
                                }
                            }
                        });
                    });
                });
            });
        }
        if !found {
            ui.label("Ingen scener matcher din søgning.");
        }
    };
    if sidebar {
        let max_height = (ui.ctx().content_rect().height() - 180.).clamp(90., 520.);
        egui::ScrollArea::vertical().max_height(max_height).show(ui, cards);
    } else {
        egui::ScrollArea::horizontal().max_height(90.).show(ui, |ui| {
            ui.horizontal_top(&mut cards);
        });
    }
    if let Some((block, direction)) = move_to {
        if app.run("script.moveScene", json!({"block": block, "direction": direction})).is_ok() {
            app.canvas.want_focus = true;
        }
        return false;
    }
    if let Some(block) = go_to {
        navigate(app, block);
        return true;
    }
    false
}

pub(super) fn show(app: &mut WordApp, ui: &mut Ui, opened: bool) {
    let Some((doc, mut panel)) = app.script_panel.take() else { return };
    let ctx = ui.ctx().clone();
    if app.ui.scene_sidebar
        && let Panel::Jump(search) = &mut panel
    {
        let scene_list = scenes(app);
        let tokens = crate::theme::Tokens::get(&ctx);
        let mut close = false;
        // Overlay the margin instead of reserving a docked column so the paper keeps its center.
        egui::Area::new(egui::Id::unique("scripter_scenes_sidebar").with(doc))
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-13., 102.))
            .order(egui::Order::Foreground)
            .show(&ctx, |ui| {
                egui::Frame::NONE.fill(tokens.panel).stroke(egui::Stroke::new(1., tokens.border)).corner_radius(8.).inner_margin(10.).show(
                    ui,
                    |ui| {
                        ui.set_width((ctx.content_rect().width() * 0.26).clamp(190., 300.));
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Scener").strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                close = ui.button("Luk").clicked();
                            });
                        });
                        scene_browser(app, ui, &scene_list, search, true);
                    },
                );
            });
        if !close && !ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            app.script_panel = Some((doc, panel));
        } else {
            app.canvas.want_focus = true;
        }
        return;
    }
    let popup_was_open = egui::Popup::is_any_open(&ctx);
    let (title, height) = match &panel {
        Panel::Cover(..) => ("Forside", 215.),
        Panel::Format(..) => ("Format", 150.),
        Panel::Cast => {
            let expanded = ctx.data(|d| d.get_temp::<CastState>(cast_state_id(doc))).is_some_and(|s| s.show_lines || s.manage || s.rename);
            ("Talere og steder", if expanded { 255. } else { 59. })
        }
        Panel::Jump(..) => ("Gå til scene", 145.),
        Panel::Help(..) => ("Skrivehjælp", 205.),
        Panel::Theme => ("Udseende", 100.),
    };
    let mut done = false;
    let t = crate::theme::Tokens::get(&ctx);
    let shown = egui::Panel::top("scripter_tab_content")
        .exact_size(height)
        .frame(egui::Frame::NONE.fill(t.ribbon).inner_margin(egui::Margin::symmetric(16, 5)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    done |= ui.button("Luk · Esc").clicked();
                });
            });
            egui::ScrollArea::vertical().id_salt(panel.tab()).max_height(ui.available_height()).show(ui, |ui| {
            match &mut panel {
                Panel::Cover(fields, size, top, align) => {
                    let apply = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(230.);
                            for (idx, (label, field)) in ["Titel", "Forfatter", "Dato / version", "Kontakt"].iter().zip(fields.iter_mut()).enumerate()
                            {
                                ui.label(*label);
                                let response = ui.text_edit_singleline(field);
                                if opened && idx == 0 {
                                    response.request_focus()
                                }
                            }

                            ui.add(egui::Slider::new(size, 12.0..=72.0).text("Titel (pt)"));
                            ui.add(egui::Slider::new(top, 10.0..=65.0).text("Placering (%)"));
                            ui.horizontal(|ui| {
                                for (v, label) in [("left", "Venstre"), ("center", "Midt"), ("right", "Højre")] {
                                    ui.selectable_value(align, v.to_string(), label);
                                }
                            });
                        });
                        cover_preview(app, ui, fields, *size, *top, align);
                    });
                    if ui.button("Anvend forside · Ctrl+Enter").clicked() || apply {
                        let [title, author, version, contact] = fields;
                        done = app
                            .run(
                                "script.cover",
                                json!({"title":title,"author":author,"version":version,"contact":contact,"size":*size,"top":*top,"align":align}),
                            )
                            .is_ok();
                    }
                }
                Panel::Format(format, name, element) => done = format_panel(app, ui, format, name, element),
                Panel::Cast => done |= cast_panel(app, ui),
                Panel::Help(query) => {
                    let search = ui.add(egui::TextEdit::singleline(query).hint_text("Søg efter fx replik, forside eller gem"));
                    if opened { search.request_focus(); }
                    let query = query.trim().to_lowercase();
                    let mut found = false;
                    egui::ScrollArea::vertical().max_height(330.).show(ui, |ui| {
                        for (title, hint) in [
                            ("Opret en scene", "Skriv scene 4 og tryk Enter. Skriv derefter EXT. SKOV - AFTEN og tryk Enter for at skrive handling."),
                            ("Vælg en sceneoverskrift", "↑ og ↓ vælger et forslag. Tab udfylder linjen. Enter på et valgt forslag går videre til handling. Esc skjuler listen."),
                            ("Skriv en replik", "Skriv talerens navn alene. Enter eller Tab gør navnet til en taler og åbner replikken."),
                            ("Redigér forsiden", "Alt+1 åbner forsiden. Ctrl+Enter anvender ændringerne."),
                            ("Skift format", "Alt+2 viser linjetyper, sideopsætning og presets."),
                            ("Find talere og scener", "Alt+3 viser talere. Alt+4 viser scener. Esc lukker panelet."),
                            ("Gem og eksportér PDF", "Ctrl+S gemmer dokumentet. Fil → Eksportér PDF… laver en læsekopi."),
                        ].into_iter().chain(Element::ALL.into_iter().map(|e| (e.label(),e.hint()))) {
                            if query.split_whitespace().all(|word| title.to_lowercase().contains(word) || hint.to_lowercase().contains(word)) {
                                found=true;
                                ui.label(egui::RichText::new(title).strong());
                                ui.label(hint);
                                ui.add_space(8.);
                            }
                        }
                        if !found { ui.label("Ingen emner matcher din søgning."); }
                    });
                }
                Panel::Theme => {
                    ui.horizontal(|ui| {
                        ui.label("Appfarve");
                        for (color, label) in [
                            (crate::theme::BrandColor::LogoGreen, "Logogrøn"),
                            (crate::theme::BrandColor::ForestGreen, "Skovgrøn"),
                        ] {
                            if ui.selectable_label(app.ui.brand_color == color, label).clicked() {
                                let _ = app.run("ui.brandColor", json!({"value":color.code()}));
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Lys og mørke");
                        for (code, label) in [("system", "System"), ("light", "Lys"), ("dark", "Mørk")] {
                            if ui.selectable_label(app.ui.theme.code() == code, label).clicked() {
                                let _ = app.run("ui.theme", json!({"value":code}));
                            }
                        }
                    });

                }
                Panel::Jump(search) => {
                    let scene_list = scenes(app);
                    done |= scene_browser(app, ui, &scene_list, search, false);
                }
            }
            });
            done |= ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        });

    // A click below the tools dismisses the active tab. Dropdown items can extend
    // into the document area, so give an open popup that click first.
    if !opened && !popup_was_open {
        done |= ctx.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|pos| pos.y > shown.response.rect.bottom()));
    }

    if done {
        app.canvas.want_focus = true
    } else {
        // These are toolbar panels. Release the document's keyboard focus
        // without blocking the other toolbar buttons.
        crate::dialogs::release_keyboard(app, &ctx);
        app.script_panel = Some((doc, panel));
    }
}
fn open_panel(app: &WordApp, n: u8) -> Panel {
    match n {
        1 => {
            let mut size = 40.;
            let mut top = 33.;
            let mut align = "center";
            if let Some(Block::Para(p)) = app.session.doc.body.first().map(|b| b.as_ref())
                && p.props.style.as_deref() == Some("ScriptCovertitle")
            {
                size = p.runs.first().and_then(|r| r.props.size).unwrap_or(size);
                let sec = &app.session.doc.last_section;
                if let Some(space) = p.props.space_before {
                    top = (space + sec.margin_top) / sec.page_h.max(1.) * 100.;
                }
                align = match p.props.align {
                    Some(wordcraft_doc::props::Align::Left) => "left",
                    Some(wordcraft_doc::props::Align::Right) => "right",
                    _ => "center",
                };
            }
            Panel::Cover(cover_fields(app), size, top, align.into())
        }
        2 => Panel::Format(
            Preset::read(&app.session.doc),
            String::new(),
            wordcraft_engine::cmd::screenplay::current(&app.session).unwrap_or(Element::Dialogue),
        ),
        3 => Panel::Cast,
        4 => Panel::Jump(String::new()),
        5 => Panel::Help(String::new()),
        _ => Panel::Theme,
    }
}

pub(super) fn open_cover(app: &mut WordApp, ctx: &Context) {
    app.script_panel = Some((app.session.document_id(), open_panel(app, 1)));
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scripter_cover_focus"), true));
    ctx.request_repaint();
}

#[derive(Clone, Default)]
struct CastState {
    name: String,
    replacement: String,
    action: bool,
    dialogue: bool,
    preview: Option<serde_json::Value>,
    show_lines: bool,
    rename: bool,
    manage: bool,
    place: bool,
    previous: String,
    value: String,
}

fn cast_state_id(document: u64) -> egui::Id {
    egui::Id::unique("scripter_cast_state").with(document)
}

fn cast_panel(app: &mut WordApp, ui: &mut Ui) -> bool {
    use wordcraft_engine::cmd::screenplay::people::cue_name;
    let id = cast_state_id(app.session.document_id());
    let mut state = ui.data_mut(|d| d.get_temp::<CastState>(id)).unwrap_or_default();
    let names = speakers(&app.session.doc).into_iter().map(|name| cue_name(&name).to_owned()).collect::<std::collections::BTreeSet<_>>();
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("cast_speaker").selected_text(if state.name.is_empty() { "Vælg taler" } else { &state.name }).show_ui(
            ui,
            |ui| {
                for name in &names {
                    if ui.selectable_label(state.name == *name, name).clicked() {
                        state.name.clone_from(name);
                        state.preview = None;
                        state.replacement.clear();
                        state.action = false;
                        state.dialogue = false;
                    }
                }
            },
        );
        if ui.add_enabled(!state.name.is_empty(), egui::Button::selectable(state.show_lines, "Find replikker")).clicked() {
            state.show_lines = !state.show_lines;
            state.manage = false;
            state.rename = false;
        }
        if ui.add_enabled(!state.name.is_empty(), egui::Button::selectable(state.rename, "Omdøb…")).clicked() {
            state.rename = !state.rename;
            state.manage = false;
            state.show_lines = false;
        }
        if ui.add(egui::Button::selectable(state.manage, "Rediger forslag")).clicked() {
            state.manage = !state.manage;
            state.rename = false;
            state.show_lines = false;
        }
    });
    let mut target = None;
    if state.manage {
        ui.horizontal_wrapped(|ui| {
            let switch = ui.selectable_value(&mut state.place, false, "Talernavne").changed()
                | ui.selectable_value(&mut state.place, true, "Steder").changed();
            if switch {
                state.previous.clear();
                state.value.clear();
            }
            let entries = if state.place { &app.session.prefs.screenplay_places } else { &app.session.prefs.screenplay_names };
            egui::ComboBox::from_id_salt("cast_suggestion")
                .selected_text(if state.previous.is_empty() { "Nyt forslag" } else { &state.previous })
                .show_ui(ui, |ui| {
                    if ui.selectable_label(state.previous.is_empty(), "Nyt forslag").clicked() {
                        state.previous.clear();
                        state.value.clear();
                    }
                    for entry in entries {
                        if ui.selectable_label(state.previous == *entry, entry).clicked() {
                            state.previous.clone_from(entry);
                            state.value.clone_from(entry);
                        }
                    }
                });
            let kind = if state.place { "place" } else { "speaker" };
            let hint = if state.place { "Fx INT. KØKKEN – DAG" } else { "Talernavn" };
            ui.add(egui::TextEdit::singleline(&mut state.value).hint_text(hint).desired_width(170.));
            if ui.add_enabled(!state.value.trim().is_empty(), egui::Button::new("Gem forslag")).clicked()
                && app.run("script.suggestion", json!({"kind":kind,"old":state.previous,"value":state.value})).is_ok()
            {
                state.previous = state.value.trim().to_uppercase();
            }
            if ui.add_enabled(!state.previous.is_empty(), egui::Button::new("Fjern forslag")).clicked()
                && app.run("script.suggestion", json!({"kind":kind,"old":state.previous})).is_ok()
            {
                state.previous.clear();
                state.value.clear();
            }
        });
    } else if state.rename && !state.name.is_empty() {
        ui.horizontal_wrapped(|ui| {
            if ui.add(egui::TextEdit::singleline(&mut state.replacement).hint_text("Nyt talernavn").desired_width(155.)).changed() {
                state.preview = None;
            }
            if ui.add_enabled(!state.replacement.trim().is_empty(), egui::Button::new("Vis ændringer")).clicked() {
                state.preview = app.run("script.renameSpeakerPreview", json!({"name":state.name,"replacement":state.replacement})).ok();
            }
        });
        if let Some(preview) = state.preview.clone() {
            let count = |index: usize| preview.get("counts").and_then(|v| v.get(index)).and_then(serde_json::Value::as_u64).unwrap_or(0);
            let fresh = preview["revision"].as_u64() == Some(app.session.rev());
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} talernavne → {}", count(0), state.replacement.trim().to_uppercase()));
                ui.add_enabled(count(1) > 0, egui::Checkbox::new(&mut state.action, format!("Omtaler i handling ({})", count(1))));
                ui.add_enabled(count(2) > 0, egui::Checkbox::new(&mut state.dialogue, format!("Omtaler i replikker ({})", count(2))));
                if ui.add_enabled(fresh, egui::Button::new("Omdøb")).clicked()
                    && app
                        .run(
                            "script.renameSpeaker",
                            json!({
                                "name":state.name,"replacement":state.replacement,"revision":preview["revision"],
                                "action":state.action,"dialogue":state.dialogue,
                            }),
                        )
                        .is_ok()
                {
                    state.name = state.replacement.trim().to_uppercase();
                    state.replacement.clear();
                    state.preview = None;
                    state.action = false;
                    state.dialogue = false;
                }
            });
            if let Some(examples) = state.preview.as_ref().and_then(|p| p["examples"].as_array()) {
                for (title, items) in ["Talernavne", "Handling", "Replikker"].into_iter().zip(examples) {
                    if let Some(items) = items.as_array().filter(|items| !items.is_empty()) {
                        egui::CollapsingHeader::new(title).show(ui, |ui| {
                            for text in items.iter().filter_map(serde_json::Value::as_str) {
                                ui.label(text);
                            }
                        });
                    }
                }
            }
        }
    }
    if state.show_lines && !state.name.is_empty() {
        let rows = wordcraft_engine::cmd::screenplay::people::lines(&app.session, &state.name).take(2_000).collect::<Vec<_>>();
        ui.label(format!("Replikker · {}", rows.len()));
        for (block, text) in rows {
            if ui.button(text).clicked() {
                target = Some(block);
            }
        }
    }
    ui.data_mut(|d| d.insert_temp(id, state));
    if let Some(block) = target {
        navigate(app, block);
        return true;
    }
    false
}
