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
    Jump(Vec<Scene>),
    Help(String),
    Theme,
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
    if ui
        .add_enabled(has_speaker_style, egui::Checkbox::new(&mut bold, "Fed skrift på talernavne"))
        .on_hover_text("Gælder talernavnene over replikker i hele manuskriptet.")
        .changed()
    {
        let _ = app.run("script.boldSpeakers", json!({"value":bold}));
    }
    ui.separator();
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
    ui.separator();
    egui::ComboBox::from_label("Linjetype").selected_text(elem.label()).show_ui(ui, |ui| {
        for e in Element::ALL {
            ui.selectable_value(elem, e, e.label());
        }
    });
    if ui.button("Brug linjetypen på den aktuelle linje").clicked() && app.run("script.element", json!({"element":elem.id()})).is_ok() {
        return true;
    }
    if let Some(e) = format.elements.get_mut(elem.id()) {
        ui.horizontal(|ui| {
            ui.label("Skrift");
            ui.text_edit_singleline(&mut e.font);
        });
        ui.horizontal(|ui| {
            measure(ui, "Størrelse", &mut e.size, false);
            measure(ui, "Linjeafstand", &mut e.line, false);
        });
        ui.horizontal(|ui| {
            measure(ui, "Indryk fra venstre", &mut e.left, true);
            measure(ui, "Fra højre", &mut e.right, true);
        });
        measure(ui, "Afstand efter", &mut e.after, false);
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Presetnavn");
        ui.text_edit_singleline(name);
    });
    if ui.add_enabled(!name.trim().is_empty() && format.valid(), egui::Button::new("Gem som preset")).clicked() {
        let _ = app.run("script.preset", json!({"format":format,"saveAs":name}));
    }
    ui.add_enabled(format.valid(), egui::Button::new("Anvend på dette manuskript")).clicked()
        && app.run("script.preset", json!({"format":format})).is_ok()
}

/// Render only the cover draft, using the same layout as PDF. Keep one texture as the fields change.
fn cover_preview(app: &WordApp, ui: &mut Ui, fields: &[String; 4], size: f32, top: f32, align: &str) {
    let sec = &app.session.doc.last_section;
    let width = 246.;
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

pub(super) fn toolbar(app: &mut WordApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let id = egui::Id::unique("script_workspace_panel").with(app.session.document_id());
    let doc = app.session.document_id();
    let mut panel = app.script_panel.take().and_then(|(owner, panel)| (owner == doc).then_some(panel));
    let is_open = panel.is_some();
    let mut opened = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("scripter_cover_focus"))).unwrap_or(false);
    let show_shortcuts = ui.available_width() >= 890.;
    for (label, icon, hint, key) in [
        ("Forside", "coverPage", "Redigér titel og forfatter", 1),
        ("Format", "styles", "Linjetyper, sideopsætning og presets", 2),
        ("Talere", "comment", "Se manuskriptets talere", 3),
        ("Scener", "bullets", "Se oversigten og gå til en scene", 4),
        ("Hjælp", "help", "Find hjælp og genveje", 5),
    ] {
        let text = if show_shortcuts { format!("{label}  Alt+{key}") } else { label.to_owned() };
        let response = crate::widgets::icon_text_button(ui, icon, &text, crate::theme::regular(12.5));
        let clicked = response.clicked();
        response.on_hover_text(format!("{hint} · Alt+{key}"));
        if clicked {
            panel = Some(open_panel(app, key));
            opened = true;
        }
    }
    ui.menu_button("Visning", |ui| {
        if ui.button("Udseende  ·  Alt+6").clicked() {
            panel = Some(Panel::Theme);
            opened = true;
            ui.close();
        }
        super::command(ui, app, "Fokus", "view.focus");
    });
    if !is_open && !opened {
        for (key, n) in [(Key::Num1, 1), (Key::Num2, 2), (Key::Num3, 3), (Key::Num4, 4), (Key::Num5, 5), (Key::Num6, 6)] {
            if shortcut(&ctx, key) {
                panel = Some(open_panel(app, n));
                opened = true;
                break;
            }
        }
    }
    let Some(mut panel) = panel else { return };
    let title = match &panel {
        Panel::Cover(..) => "Forside",
        Panel::Format(..) => "Side og presets",
        Panel::Cast => "Talere",
        Panel::Jump(_) => "Gå til scene",
        Panel::Help(..) => "Skrivehjælp",
        Panel::Theme => "Udseende",
    };
    let mut done = false;
    let shown = egui::Window::new(title)
        .id(id.with("window"))
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .default_width(360.)
        .collapsible(false)
        .show(&ctx, |ui| {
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
                Panel::Cast => {
                    let people = speakers(&app.session.doc);
                    if people.is_empty() {
                        ui.label("Her vises talere, når du har skrevet deres første replik.");
                    }
                    egui::ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                        for name in people {
                            ui.horizontal(|ui| {
                                ui.label(&name);
                                if !app.session.prefs.screenplay_names.contains(&name) && ui.button("Gem til andre manuskripter").clicked() {
                                    let _ = app.run("script.remember", json!({"name":name}));
                                }
                            });
                        }
                    });
                }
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
                        for (code, label) in [("system", "System"), ("light", "Lys"), ("dark", "Mørk")] {
                            if ui.selectable_label(app.ui.theme.code() == code, label).clicked() {
                                let _ = app.run("ui.theme", json!({"value":code}));
                            }
                        }
                    });

                }
                Panel::Jump(scenes) => {
                    if scenes.is_empty() {
                        ui.weak("Skriv en sceneoverskrift for at føje den til oversigten.");
                    }
                    let caret = app.session.sel.focus.path.0.first().copied().unwrap_or(0) as usize;
                    let selected = scenes.iter().rposition(|scene| scene.block <= caret);
                    egui::ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                        for (index, scene) in scenes.iter().enumerate() {
                            let mut label = scene.title.clone();
                            if let Some(line) = scene.preview.lines().next().filter(|line| !line.is_empty()) {
                                label.push('\n');
                                label.push_str(line);
                            }
                            let button = egui::Button::new(label).selected(selected == Some(index)).min_size(egui::vec2(ui.available_width(), 43.));
                            if ui.add(button).clicked() {
                                navigate(app, scene.block);
                                done = true;
                            }
                        }
                    });
                }
            }
            done |= ui.button("Luk  ·  Esc").clicked() || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        });

    // These browsing panels have no unapplied form fields to discard.
    if !opened
        && matches!(panel, Panel::Cast | Panel::Jump(_) | Panel::Help(..) | Panel::Theme)
        && let Some(shown) = &shown
    {
        done |= ctx.input(|input| {
            input.events.iter().any(|event| {
                matches!(event, egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, .. }
                    if !shown.response.rect.contains(*pos)
                        && app.canvas.canvas_rect.is_some_and(|view| view.contains(*pos))
                        && app.canvas.page_rects.iter().any(|page| page.contains(*pos)))
            })
        });
    }

    if done {
        app.canvas.want_focus = true
    } else {
        if let Some(shown) = shown {
            crate::dialogs::block_behind(app, &ctx, &shown.response);
        }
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
        2 => Panel::Format(Preset::read(&app.session.doc), String::new(), Element::Dialogue),
        3 => Panel::Cast,
        4 => Panel::Jump(scenes(app)),
        5 => Panel::Help(String::new()),
        _ => Panel::Theme,
    }
}

pub(super) fn open_cover(app: &mut WordApp, ctx: &Context) {
    app.script_panel = Some((app.session.document_id(), open_panel(app, 1)));
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scripter_cover_focus"), true));
    ctx.request_repaint();
}
