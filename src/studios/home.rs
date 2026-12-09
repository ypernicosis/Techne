//! The techne hub: the five studios, the works being assembled, and the
//! dialogs that carry a product from one studio into a work.

use crate::app::App;
use crate::studios::{Kind, NewWork, Studio};
use crate::theme::Palette;
use eframe::egui::{self, RichText, Sense};
use techne_core::techne::{slug, Asset, Studio as Craft, Work, WorkKind};

pub fn craft_icon(c: Craft) -> &'static str {
    match c {
        Craft::Literature => crate::icons::BOOK_OPEN_TEXT,
        Craft::Visual => crate::icons::BRUSH,
        Craft::Cinema => crate::icons::FILM,
        Craft::Audio => crate::icons::MUSIC,
        Craft::Dev => crate::icons::CODE,
    }
}

pub fn kind_icon(k: Kind) -> &'static str {
    match k.craft() {
        Some(c) => craft_icon(c),
        None => crate::icons::GRID_2X2,
    }
}

fn mark(ui: &mut egui::Ui, center: egui::Pos2, r: f32, p: Palette) {
    let painter = ui.painter();
    painter.circle_stroke(center, r, egui::Stroke::new(1.6_f32, p.text));
    // two medianizes at 13°, the cut of the plate
    let a = 13.0_f32.to_radians();
    for sign in [1.0f32, -1.0] {
        let d = egui::vec2(a.cos() * r, sign * a.sin() * r);
        painter.line_segment([center - d, center + d], egui::Stroke::new(1.0_f32, p.text));
    }
    painter.circle_filled(center, r * 0.22, egui::Color32::from_rgb(0x9B, 0xD3, 0xEA));
}

fn counts(app: &App) -> [usize; 5] {
    let Some(v) = &app.vault else { return [0; 5] };
    let mut c = [0usize; 5];
    for e in &v.files {
        if e.folder {
            continue;
        }
        let ext = e.path.rsplit_once('.').map(|(_, x)| x.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "storyboard" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "glb" | "gltf" | "obj" | "stl" | "3mf" | "step" => c[1] += 1,
            "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" | "cinema" => c[2] += 1,
            "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "aiff" | "aif" => c[3] += 1,
            "rs" | "py" | "js" | "ts" | "c" | "h" | "cpp" | "hpp" | "go" | "java" | "cs" | "json" | "toml" | "yaml" | "yml" | "pcb" => c[4] += 1,
            _ => {}
        }
    }
    if let Some(sc) = app.sc.as_ref() {
        if let Ok(ix) = v.index.read() {
            c[0] = techne_core::scriptorium::book::books(&ix, &sc.author()).len();
        }
    }
    c
}

fn studio_row(ui: &mut egui::Ui, kind: Kind, count: usize, n: usize, p: Palette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 64.0), Sense::click());
    let hover = resp.hovered();
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    if hover {
        ui.painter().rect_filled(rect.shrink2(egui::vec2(0.0, 1.0)), 10.0, p.bg_hover);
    }
    let cy = rect.center().y;
    let x = rect.left() + 14.0;
    // the number of the craft, like the plate of an index
    ui.painter().text(egui::pos2(x, cy), egui::Align2::LEFT_CENTER, format!("{n:02}"), egui::FontId::proportional(10.0), if hover { p.accent_strong } else { p.faint });
    ui.painter().text(egui::pos2(x + 36.0, cy), egui::Align2::CENTER_CENTER, kind_icon(kind), crate::kit::icon_font(16.0), if hover { p.accent_strong } else { p.muted });
    // "Literature studio", the craft in ink and the word studio in the margin
    let mut job = egui::text::LayoutJob::default();
    job.append(kind.craft().map(Craft::label).unwrap_or("Techne"), 0.0, egui::TextFormat { font_id: crate::kit::medium(14.5), color: p.text, ..Default::default() });
    job.append(" studio", 0.0, egui::TextFormat { font_id: egui::FontId::proportional(14.5), color: p.faint, ..Default::default() });
    let title = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(egui::pos2(x + 60.0, cy - 10.0 - title.size().y / 2.0), title, p.text);
    let about = kind.craft().map(Craft::about).unwrap_or("");
    ui.painter().text(egui::pos2(x + 60.0, cy + 12.0), egui::Align2::LEFT_CENTER, about, egui::FontId::proportional(11.5), p.muted);
    ui.painter().text(
        egui::pos2(rect.right() - 40.0, cy),
        egui::Align2::RIGHT_CENTER,
        format!("{count} {}", if count == 1 { "produto" } else { "produtos" }),
        egui::FontId::proportional(11.0),
        p.faint,
    );
    ui.painter().text(egui::pos2(rect.right() - 14.0, cy), egui::Align2::CENTER_CENTER, crate::icons::ARROW_RIGHT, crate::kit::icon_font(14.0), if hover { p.accent_strong } else { p.faint });
    ui.painter().hline((rect.left() + 60.0)..=rect.right(), rect.bottom(), egui::Stroke::new(1.0_f32, p.border));
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

impl App {
    /// The hub and the work view.
    pub(crate) fn techne_ui(&mut self, st: &mut Studio, ui: &mut egui::Ui) -> bool {
        if let Some(id) = st.work.clone() {
            if st.works.find(&id).is_none() {
                st.work = None;
            }
        }
        if st.work.is_some() {
            self.work_ui(st, ui)
        } else {
            self.hub_ui(st, ui)
        }
    }

    fn hub_ui(&mut self, st: &mut Studio, ui: &mut egui::Ui) -> bool {
        let p = self.palette;
        let counts = counts(self);
        let mut go: Option<Kind> = None;
        let mut open_work: Option<String> = None;
        let mut new_work = false;
        egui::ScrollArea::vertical().id_salt("techne-hub").auto_shrink([false, false]).show(ui, |ui| {
            let w = ui.available_width().min(920.0);
            let side = ((ui.available_width() - w) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(w);
                    ui.add_space(36.0);

                    // the frontispiece: the plate, the word and the two doors
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(52.0, 52.0), Sense::hover());
                        mark(ui, r.center(), 21.0, p);
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.add_space(1.0);
                            ui.label(RichText::new("techne").font(crate::kit::serif_italic(38.0)).color(p.text));
                            crate::kit::eyebrow(ui, "os cinco ofícios numa casa só", p);
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::kit::icon_button(ui, crate::icons::SETTINGS, "configurações", app_settings(self), p).clicked() {
                                self.settings_open = !self.settings_open;
                            }
                            ui.add_space(2.0);
                            let vault = self.vault.as_ref().map(|v| {
                                (v.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| v.root.display().to_string()), v.root.display().to_string())
                            });
                            if let Some((name, path)) = vault {
                                if crate::kit::button(ui, Some(crate::icons::FOLDER_CLOSED), &format!("cofre · {name}"), p)
                                    .on_hover_text(format!("Trocar de cofre\n{path}"))
                                    .clicked()
                                {
                                    st.switch_vault = true;
                                }
                                ui.add_space(2.0);
                            }
                            if crate::kit::button(ui, Some(crate::icons::DOWNLOAD), "baixar", p).on_hover_text("Baixar vídeo/áudio da internet para o cofre").clicked() {
                                st.kind = Kind::Cinema;
                                st.cinema.downloads.open_video();
                            }
                            ui.add_space(2.0);
                            let tip = if st.bridge.found() { format!("Abrir o ateliet neste cofre · {}", st.bridge.status) } else { st.bridge.status.clone() };
                            if crate::kit::button(ui, Some(crate::icons::EXTERNAL_LINK), "ateliet", p).on_hover_text(tip).clicked() {
                                if let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) {
                                    if let Err(e) = st.bridge.launch(&root) {
                                        st.toast = Some(e);
                                    }
                                }
                            }
                        });
                    });
                    ui.add_space(30.0);
                    crate::kit::rule(ui, p);
                    ui.add_space(22.0);

                    // the five crafts, read as an index rather than a shelf
                    ui.horizontal(|ui| {
                        crate::kit::eyebrow(ui, "os estúdios", p);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new("cinco ofícios").size(10.5).color(p.faint));
                        });
                    });
                    ui.add_space(6.0);
                    for (n, c) in Craft::ALL.iter().enumerate() {
                        let k = Kind::from_craft(*c);
                        if studio_row(ui, k, counts[n], n + 1, p).clicked() {
                            go = Some(k);
                        }
                    }
                    ui.add_space(38.0);

                    // the works that join the crafts
                    ui.horizontal(|ui| {
                        crate::kit::eyebrow(ui, "as obras", p);
                        ui.add_space(8.0);
                        ui.label(RichText::new(format!("{} · o que os estúdios fazem juntos", st.works.items.len())).size(10.5).color(p.faint));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::kit::primary_icon(ui, crate::icons::PLUS, "nova obra", p).clicked() {
                                new_work = true;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    if st.works.items.is_empty() {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 84.0), Sense::hover());
                        let g = ui.painter().layout(
                            "Nenhuma obra ainda. Uma obra junta um livro, um filme, um jogo ou uma placa: cada estúdio entrega o seu produto e o techne recolhe tudo numa pasta.".into(),
                            egui::FontId::proportional(12.0),
                            p.faint,
                            (rect.width() - 40.0).min(560.0),
                        );
                        ui.painter().galley(egui::pos2(rect.left() + 14.0, rect.center().y - g.size().y / 2.0), g, p.faint);
                    }
                    for wk in st.works.items.iter() {
                        if work_row(ui, wk, p).clicked() {
                            open_work = Some(wk.id.clone());
                        }
                    }
                    ui.add_space(40.0);
                    crate::kit::rule(ui, p);
                    ui.add_space(14.0);

                    let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else { return };
                    let sum = techne_core::vault_layout::scan(&root);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} notas do ateliet · {} produtos techne · {} mídias", sum.notes, sum.techne, sum.shared)).size(10.5).color(p.faint)).on_hover_text(techne_core::vault_layout::rules());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::kit::quiet(ui, Some(crate::icons::FOLDER_OPEN), "abrir a pasta", p).clicked() {
                                let _ = open::that(&root);
                            }
                        });
                    });
                    ui.label(RichText::new("O cofre é a fonte da verdade: um produto é um arquivo, e a obra recolhe os arquivos numa pasta final.").size(10.5).color(p.faint));
                    ui.add_space(20.0);
                });
            });
        });
        if let Some(k) = go {
            st.kind = k;
            st.work = None;
        }
        if let Some(id) = open_work {
            st.open_work(&id);
        }
        if new_work {
            st.new_work = Some(NewWork::default());
        }
        true
    }

    fn work_ui(&mut self, st: &mut Studio, ui: &mut egui::Ui) -> bool {
        let p = self.palette;
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else { return true };
        let id = st.work.clone().unwrap();
        let Some(work) = st.works.find(&id).cloned() else {
            st.work = None;
            return true;
        };
        let mut back = false;
        let mut collect = false;
        let mut remove = None;
        let mut open_asset: Option<String> = None;
        let mut go: Option<Kind> = None;
        let mut send: Option<Craft> = None;
        let mut delete = false;
        egui::ScrollArea::vertical().id_salt("techne-work").auto_shrink([false, false]).show(ui, |ui| {
            let w = ui.available_width().min(980.0);
            let side = ((ui.available_width() - w) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(w);
                    ui.add_space(22.0);
                    if crate::kit::quiet(ui, Some(crate::icons::CHEVRON_LEFT), "todas as obras", p).clicked() {
                        back = true;
                    }
                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(52.0, 52.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 21.0, p.accent_soft);
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, work_icon(work.kind), crate::kit::icon_font(20.0), p.accent_strong);
                        ui.add_space(14.0);
                        ui.vertical(|ui| {
                            crate::kit::eyebrow(ui, work.kind.label(), p);
                            ui.add_space(3.0);
                            ui.label(RichText::new(&work.title).font(crate::kit::serif(31.0)).color(p.text));
                            ui.add_space(2.0);
                            ui.label(RichText::new(work.kind.about()).size(11.5).color(p.faint));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::kit::primary_icon(ui, crate::icons::ARCHIVE, "coletar obra", p).clicked() {
                                collect = true;
                            }
                        });
                    });
                    ui.add_space(22.0);
                    crate::kit::rule(ui, p);
                    ui.add_space(18.0);

                    // the brief: a line of the dossier, written directly on the page
                    crate::kit::eyebrow(ui, "a obra em uma linha", p);
                    ui.add_space(4.0);
                    let mut brief = work.brief.clone();
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut brief)
                            .hint_text("o que esta obra é")
                            .font(egui::FontId::proportional(14.0))
                            .desired_width(f32::INFINITY)
                            .frame(egui::Frame::NONE),
                    );
                    if r.changed() {
                        if let Some(wk) = st.works.find_mut(&id) {
                            wk.brief = brief;
                            st.works_dirty = true;
                        }
                    }
                    ui.add_space(2.0);
                    crate::kit::rule(ui, p);

                    // the pipeline: a line with a node for each craft
                    ui.add_space(26.0);
                    ui.horizontal(|ui| {
                        crate::kit::eyebrow(ui, "o pipeline", p);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new("o que cada estúdio entrega").size(10.5).color(p.faint));
                        });
                    });
                    ui.add_space(10.0);
                    let roles = work.kind.roles();
                    let n = roles.len().max(1);
                    let gap = 16.0;
                    let cw = ((w - gap * n.saturating_sub(1) as f32) / n as f32).max(108.0);
                    let (area, _) = ui.allocate_exact_size(egui::vec2(w, 150.0), Sense::hover());
                    let top = area.top();
                    let line_y = top + 12.0;
                    let node_x = |i: usize| area.left() + i as f32 * (cw + gap) + 6.0;
                    if n > 1 {
                        ui.painter().hline(node_x(0)..=node_x(n - 1), line_y, egui::Stroke::new(1.0_f32, p.border));
                    }
                    for (i, (craft, role)) in roles.iter().enumerate() {
                        let assets: Vec<&Asset> = work.assets.iter().filter(|a| a.studio == *craft).collect();
                        let x = area.left() + i as f32 * (cw + gap);
                        let node = egui::pos2(x + 6.0, line_y);
                        if assets.is_empty() {
                            ui.painter().circle_filled(node, 4.5, p.bg);
                            ui.painter().circle_stroke(node, 4.5, egui::Stroke::new(1.0_f32, p.border_strong));
                        } else {
                            ui.painter().circle_filled(node, 4.5, p.accent_strong);
                        }
                        // the number sits above the node, off the line
                        ui.painter().text(egui::pos2(x + 6.0, line_y - 10.0), egui::Align2::CENTER_BOTTOM, format!("{:02}", i + 1), egui::FontId::proportional(9.5), p.faint);
                        ui.painter().text(egui::pos2(x, top + 36.0), egui::Align2::LEFT_CENTER, craft_icon(*craft), crate::kit::icon_font(13.0), p.muted);
                        ui.painter().text(egui::pos2(x + 20.0, top + 36.0), egui::Align2::LEFT_CENTER, craft.label(), crate::kit::medium(12.0), p.text);
                        ui.painter().text(egui::pos2(x, top + 54.0), egui::Align2::LEFT_CENTER, *role, egui::FontId::proportional(10.5), p.faint);
                        if let Some(a) = assets.first() {
                            let mut job = egui::text::LayoutJob::single_section(a.title.clone(), egui::TextFormat { font_id: egui::FontId::proportional(11.5), color: p.text, ..Default::default() });
                            job.wrap = egui::text::TextWrapping::truncate_at_width((cw - 8.0).max(60.0));
                            let g = ui.fonts_mut(|f| f.layout_job(job));
                            ui.painter().galley(egui::pos2(x, top + 72.0), g, p.text);
                            if assets.len() > 1 {
                                ui.painter().text(egui::pos2(x, top + 90.0), egui::Align2::LEFT_CENTER, format!("+{}", assets.len() - 1), egui::FontId::proportional(9.5), p.faint);
                            }
                        } else {
                            ui.painter().text(egui::pos2(x, top + 76.0), egui::Align2::LEFT_CENTER, "falta", egui::FontId::proportional(11.0), p.muted);
                        }
                        let open = egui::Rect::from_min_size(egui::pos2(x, top + 110.0), egui::vec2(42.0, 20.0));
                        let rr = ui.interact(open, egui::Id::new(("pipe-open", craft.id())), Sense::click());
                        ui.painter().text(open.left_center(), egui::Align2::LEFT_CENTER, "abrir", egui::FontId::proportional(10.5), if rr.hovered() { p.accent_strong } else { p.text });
                        if rr.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if rr.clicked() {
                            go = Some(Kind::from_craft(*craft));
                        }
                        if st.asset_for(*craft, &root).is_some() {
                            let add = open.translate(egui::vec2(46.0, 0.0));
                            let rr2 = ui.interact(add, egui::Id::new(("pipe-add", craft.id())), Sense::click());
                            let col = if rr2.hovered() { p.accent_strong } else { p.accent_strong.gamma_multiply(0.8) };
                            ui.painter().text(add.left_center(), egui::Align2::LEFT_CENTER, "usar atual", egui::FontId::proportional(10.5), col);
                            if rr2.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if rr2.clicked() {
                                send = Some(*craft);
                            }
                        }
                        if i + 1 < n {
                            let vx = x + cw + gap / 2.0;
                            ui.painter().vline(vx, (top + 30.0)..=(area.bottom() - 12.0), egui::Stroke::new(1.0_f32, p.border));
                        }
                    }

                    // the products of the work
                    ui.add_space(30.0);
                    crate::kit::eyebrow(ui, &format!("produtos · {}", work.assets.len()), p);
                    ui.add_space(4.0);
                    if work.assets.is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new("Abra um estúdio, faça um produto e use \"enviar para obra\" — ele aparece aqui.").size(12.0).color(p.faint));
                        ui.add_space(4.0);
                    }
                    for (i, a) in work.assets.iter().enumerate() {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 40.0), Sense::hover());
                        let cy = rect.center().y;
                        let row = ui.interact(rect, egui::Id::new(("asset-row", i)), Sense::hover());
                        if row.hovered() {
                            ui.painter().rect_filled(rect, 8.0, p.bg_hover);
                        }
                        ui.painter().text(egui::pos2(rect.left() + 12.0, cy), egui::Align2::CENTER_CENTER, craft_icon(a.studio), crate::kit::icon_font(14.0), p.muted);
                        ui.painter().text(egui::pos2(rect.left() + 34.0, cy), egui::Align2::LEFT_CENTER, a.studio.label(), egui::FontId::proportional(10.5), p.faint);
                        let title_rect = egui::Rect::from_min_max(egui::pos2(rect.left() + 118.0, rect.top()), egui::pos2(rect.left() + 330.0, rect.bottom()));
                        let tr = ui.interact(title_rect, egui::Id::new(("asset-open", i)), Sense::click());
                        let mut job = egui::text::LayoutJob::single_section(a.title.clone(), egui::TextFormat { font_id: egui::FontId::proportional(12.5), color: if tr.hovered() { p.accent_strong } else { p.text }, ..Default::default() });
                        job.wrap = egui::text::TextWrapping::truncate_at_width(206.0);
                        let g = ui.fonts_mut(|f| f.layout_job(job));
                        ui.painter().galley(egui::pos2(rect.left() + 118.0, cy - g.size().y / 2.0), g, p.text);
                        if tr.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if tr.clicked() {
                            open_asset = Some(a.path.clone());
                        }
                        let mut job = egui::text::LayoutJob::single_section(a.path.clone(), egui::TextFormat { font_id: egui::FontId::proportional(10.5), color: p.faint, ..Default::default() });
                        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - rect.left() - 470.0).max(60.0));
                        let g = ui.fonts_mut(|f| f.layout_job(job));
                        ui.painter().galley(egui::pos2(rect.left() + 344.0, cy - g.size().y / 2.0), g, p.faint);
                        if row.hovered() {
                            let del = egui::Rect::from_min_size(egui::pos2(rect.right() - 66.0, cy - 14.0), egui::vec2(56.0, 28.0));
                            let dr = ui.interact(del, egui::Id::new(("asset-del", i)), Sense::click());
                            let col = if dr.hovered() { p.error } else { p.faint };
                            ui.painter().text(egui::pos2(del.left() + 10.0, cy), egui::Align2::CENTER_CENTER, crate::icons::TRASH_2, crate::kit::icon_font(12.0), col);
                            ui.painter().text(egui::pos2(del.right(), cy), egui::Align2::RIGHT_CENTER, "tirar", egui::FontId::proportional(10.5), col);
                            if dr.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if dr.clicked() {
                                remove = Some(i);
                            }
                        }
                        ui.painter().hline((rect.left() + 34.0)..=rect.right(), rect.bottom(), egui::Stroke::new(1.0_f32, p.border));
                    }

                    ui.add_space(28.0);
                    crate::kit::rule(ui, p);
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if crate::kit::quiet(ui, Some(crate::icons::TRASH_2), "excluir a obra", p).clicked() {
                            delete = true;
                        }
                        if let Some(dir) = st.works.find(&id) {
                            let out = root.join("Obras").join(slug(&dir.title));
                            if out.is_dir() && crate::kit::quiet(ui, Some(crate::icons::FOLDER_OPEN), "abrir a pasta coletada", p).clicked() {
                                let _ = open::that(out);
                            }
                        }
                    });
                    ui.add_space(24.0);
                });
            });
        });
        if back {
            st.work = None;
            return true;
        }
        if let Some(k) = go {
            st.kind = k;
            st.work = None;
        }
        if let Some(craft) = send {
            let ok = st.send(&root, &id, craft);
            st.toast = Some(if ok { format!("{} enviado para \"{}\".", craft.label(), work.title) } else { format!("{} não tem um produto aberto agora.", craft.label()) }.into());
            if ok {
                if let Err(e) = st.works.save(&root) {
                    st.toast = Some(format!("Não foi possível salvar a obra: {e}"));
                }
            }
        }
        if let Some(i) = remove {
            if let Some(wk) = st.works.find_mut(&id) {
                if i < wk.assets.len() {
                    wk.assets.remove(i);
                    st.works_dirty = true;
                }
            }
        }
        if let Some(path) = open_asset {
            let abs = if std::path::Path::new(&path).is_absolute() { std::path::PathBuf::from(&path) } else { root.join(&path) };
            let _ = open::that(abs);
        }
        if collect {
            match st.works.collect(&root, &id) {
                Ok(dir) => {
                    if let Some(v) = self.vault.as_mut() {
                        v.rescan();
                    }
                    st.toast = Some(format!("Obra coletada em {}", dir.display()));
                }
                Err(e) => st.toast = Some(e),
            }
        }
        if delete {
            st.works.remove(&id);
            st.works_dirty = true;
            st.work = None;
            st.toast = Some("Obra excluída do registro (os arquivos ficam).".into());
        }
        true
    }

    /// The dialogs shared by every studio: new work, send a product, and the
    /// toast of the suite.
    pub(crate) fn studio_dialogs(&mut self, st: &mut Studio, ctx: &egui::Context) {
        let p = self.palette;
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else { return };
        if let Some(mut nw) = st.new_work.take() {
            let mut open = true;
            let mut keep = true;
            egui::Window::new(RichText::new("nova obra").font(crate::kit::bold(15.0)))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.label(RichText::new("Uma obra junta os produtos de um ou mais estúdios num produto final.").size(11.5).color(p.muted));
                    ui.add_space(10.0);
                    ui.label(RichText::new("título").size(11.0).color(p.faint));
                    ui.add(egui::TextEdit::singleline(&mut nw.title).hint_text("A Cidade e as Serras").desired_width(f32::INFINITY));
                    ui.label(RichText::new("tipo").size(11.0).color(p.faint));
                    egui::ComboBox::from_id_salt("new-work-kind").width(340.0).selected_text(nw.kind.label()).show_ui(ui, |ui| {
                        for k in WorkKind::ALL {
                            if ui.selectable_label(nw.kind == k, format!("{} — {}", k.label(), k.about())).clicked() {
                                nw.kind = k;
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(RichText::new("o pipeline").size(11.0).color(p.faint));
                    for (craft, role) in nw.kind.roles() {
                        ui.label(RichText::new(format!("  {} · {role}", craft.label())).size(11.0).color(p.muted));
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if crate::kit::primary(ui, "criar obra", p).clicked() {
                            let id = st.works.create(&nw.title, nw.kind).id.clone();
                            if let Some(w) = st.works.find_mut(&id) {
                                w.brief = nw.brief.clone();
                            }
                            st.works_dirty = true;
                            st.work = Some(id);
                            st.kind = Kind::Home;
                            st.new_work = None;
                            keep = false;
                            if let Err(e) = st.works.save(&root) {
                                st.toast = Some(format!("Não foi possível salvar: {e}"));
                            }
                        }
                        if crate::kit::quiet(ui, None, "cancelar", p).clicked() {
                            st.new_work = None;
                            keep = false;
                        }
                    });
                });
            if !open {
                keep = false;
            }
            if keep && st.new_work.is_none() {
                st.new_work = Some(nw);
            }
        }
        if let Some(asset) = st.pending_asset.take() {
            let mut chosen: Option<String> = st.work.clone().or_else(|| st.works.items.first().map(|w| w.id.clone()));
            let mut close = false;
            let mut send = false;
            egui::Window::new(RichText::new("enviar para obra").font(crate::kit::bold(15.0)))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.label(RichText::new(format!("{} · {}", asset.studio.label(), asset.title)).font(crate::kit::medium(13.0)).color(p.text));
                    ui.label(RichText::new(&asset.path).size(10.5).color(p.faint));
                    ui.add_space(10.0);
                    ui.label(RichText::new("qual obra recebe este produto?").size(11.5).color(p.muted));
                    for w in &st.works.items {
                        if ui.radio(chosen.as_deref() == Some(w.id.as_str()), format!("{}  ·  {}", w.title, w.kind.label())).clicked() {
                            chosen = Some(w.id.clone());
                        }
                    }
                    if st.works.items.is_empty() {
                        ui.label(RichText::new("Nenhuma obra ainda: crie uma no techne.").size(11.5).color(p.faint));
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if crate::kit::primary(ui, "enviar", p).clicked() {
                            send = true;
                        }
                        if crate::kit::quiet(ui, None, "cancelar", p).clicked() {
                            close = true;
                        }
                    });
                });
            if send {
                if let Some(id) = chosen {
                    let title = st.works.find(&id).map(|w| w.title.clone()).unwrap_or_default();
                    if let Some(w) = st.works.find_mut(&id) {
                        let role = w.role_of(asset.studio).to_string();
                        let mut asset = asset.clone();
                        if asset.role.is_empty() {
                            asset.role = role;
                        }
                        w.add(asset.clone());
                        st.works_dirty = true;
                        if let Err(e) = st.works.save(&root) {
                            st.toast = Some(format!("Não foi possível salvar: {e}"));
                        } else {
                            st.toast = Some(format!("\"{}\" enviado para \"{title}\".", asset.title));
                        }
                    }
                }
                close = true;
            }
            if !close {
                st.pending_asset = Some(asset);
            }
        }
        if let Some(t) = st.toast.take() {
            self.toast(t);
        }
    }
}

fn app_settings(app: &App) -> bool {
    app.settings_open
}

fn work_icon(k: WorkKind) -> &'static str {
    match k {
        WorkKind::Book => crate::icons::BOOK,
        WorkKind::Comic => crate::icons::BOOK_OPEN_TEXT,
        WorkKind::Film => crate::icons::CLAPPERBOARD,
        WorkKind::Album => crate::icons::MUSIC,
        WorkKind::Game => crate::icons::PUZZLE,
        WorkKind::Circuit => crate::icons::COMPONENT,
        WorkKind::Other => crate::icons::SHAPES,
    }
}

fn work_row(ui: &mut egui::Ui, w: &Work, p: Palette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 66.0), Sense::click());
    let hover = resp.hovered();
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    if hover {
        ui.painter().rect_filled(rect.shrink2(egui::vec2(0.0, 1.0)), 10.0, p.bg_hover);
    }
    let cy = rect.center().y;
    let x = rect.left() + 14.0;
    ui.painter().text(egui::pos2(x + 8.0, cy), egui::Align2::CENTER_CENTER, work_icon(w.kind), crate::kit::icon_font(16.0), if hover { p.accent_strong } else { p.muted });
    ui.painter().text(egui::pos2(x + 38.0, cy - 9.0), egui::Align2::LEFT_CENTER, &w.title, crate::kit::medium(13.5), p.text);
    let names: String = if w.assets.is_empty() {
        "o que vai ser feito, junto".to_string()
    } else {
        let mut v: Vec<&str> = Vec::new();
        for a in &w.assets {
            if !v.contains(&a.studio.label()) {
                v.push(a.studio.label());
            }
        }
        v.join(" · ")
    };
    ui.painter().text(egui::pos2(x + 38.0, cy + 10.0), egui::Align2::LEFT_CENTER, format!("{} · {names}", w.kind.label()), egui::FontId::proportional(11.0), p.faint);
    let roles = w.kind.roles().len().max(1);
    let done = roles.saturating_sub(w.missing().len());
    let right = rect.right() - 14.0;
    ui.painter().text(egui::pos2(right, cy), egui::Align2::CENTER_CENTER, crate::icons::ARROW_RIGHT, crate::kit::icon_font(14.0), if hover { p.accent_strong } else { p.faint });
    let track = egui::Rect::from_min_size(egui::pos2(right - 130.0, cy - 1.5), egui::vec2(96.0, 3.0));
    ui.painter().rect_filled(track, 1.5, p.bg_active);
    let mut fill = track;
    fill.set_width(track.width() * done as f32 / roles as f32);
    ui.painter().rect_filled(fill, 1.5, p.accent_strong);
    ui.painter().text(egui::pos2(track.left() - 12.0, cy), egui::Align2::RIGHT_CENTER, format!("{done}/{roles}"), egui::FontId::proportional(10.5), p.faint);
    ui.painter().hline((rect.left() + 38.0)..=rect.right(), rect.bottom(), egui::Stroke::new(1.0_f32, p.border));
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}
