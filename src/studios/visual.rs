//! Visual studio: the vault's pictures and a storyboard on the same screen.
//!
//! It is the old ateliet image mode and the storyboard editor brought into
//! techne. The left pane is the same `images_ui` library, with its mosaic and
//! viewer; the right pane is the same `BoardEditor` that opens a `.storyboard`
//! in a tab. Sending a picture to the board is the handoff between the two.

use crate::app::App;
use crate::studios::{header, Studio};
use eframe::egui;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use techne_core::opencode;
use techne_core::mesh::{Mesh, Vec3};
use techne_core::raster;
use techne_core::native::{Kind as NativeKind, Package};
use techne_core::sprite_light;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Studio,
    Model,
    Mesh,
    Light,
    Lace,
    Print,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SelectMode {
    #[default]
    Vertex,
    Edge,
    Face,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MeshTool {
    #[default]
    Select,
    Move,
    Rotate,
    Scale,
    Extrude,
    Inset,
    Subdivide,
}

pub struct MeshDrag {
    start: egui::Pos2,
    original: Vec<Vec3>,
    sel: HashSet<u32>,
}


/// The visual studio's own state, kept while the app runs.
pub struct Visual {
    pub tab: Tab,
    pub board: Option<crate::board_ui::BoardEditor>,
    pub path: Option<String>,
    /// The image pane's share of the width (0.25 to 0.75).
    pub split: f32,
    /// The vault's storyboards, in path order.
    pub boards: Vec<String>,
    /* ── modelagem 3D, pelo Forma ─────────────────────────────────────── */
    pub model_name: String,
    pub model_src: String,
    pub model_rel: Option<String>,
    pub model_log: String,
    pub model_done: bool,
    model_preview: Option<(String, egui::TextureHandle)>,
    model_job: Option<Receiver<Result<(String, PathBuf, String), String>>>,
    /* ── OpenCode → Forma ─────────────────────────────────────────────── */
    pub opencode: opencode::Config,
    pub opencode_prompt: String,
    pub opencode_status: String,
    opencode_job: Option<Receiver<Result<String, String>>>,
    /* ── malha manual ─────────────────────────────────────────────────── */
    pub mesh: Mesh,
    pub mesh_name: String,
    pub mesh_rel: Option<String>,
    pub mesh_sel: HashSet<u32>,
    pub mesh_faces: HashSet<usize>,
    pub mesh_edit: bool,
    pub mesh_select: SelectMode,
    pub mesh_tool: MeshTool,
    pub mesh_yaw: f32,
    pub mesh_pitch: f32,
    pub mesh_dist: f32,
    pub mesh_status: String,
    pub mesh_dirty: bool,
    mesh_drag: Option<MeshDrag>,
    mesh_rev: u64,
    mesh_tex: Option<(u64, [u32; 5], egui::TextureHandle)>,
    /* ── luz de sprite ─────────────────────────────────────────────────── */
    pub light: sprite_light::Sprite,
    pub light_normal: Option<sprite_light::Sprite>,
    pub light_settings: sprite_light::Settings,
    pub light_path: String,
    pub light_status: String,
    light_rev: u64,
    light_tex: Option<(u64, egui::TextureHandle)>,
    /* ── retícula e bordas rasgadas ────────────────────────────────────── */
    pub print: crate::studios::print::PrintRoom,
}

impl Default for Visual {
    fn default() -> Self {
        Visual {
            tab: Tab::Studio,
            board: None,
            path: None,
            split: 0.42,
            boards: Vec::new(),
            model_name: "peça".into(),
            model_src: EXAMPLE.into(),
            model_rel: None,
            model_log: String::new(),
            model_done: false,
            model_preview: None,
            model_job: None,
            opencode: opencode::Config::default(),
            opencode_prompt: "Uma peça de mesa em forma de anel, com uma base chanfrada, em milímetros.".into(),
            opencode_status: String::new(),
            opencode_job: None,
            mesh: Mesh::cube(40.0),
            mesh_name: "peça".into(),
            mesh_rel: None,
            mesh_sel: HashSet::new(),
            mesh_faces: HashSet::new(),
            mesh_edit: false,
            mesh_select: SelectMode::default(),
            mesh_tool: MeshTool::default(),
            mesh_yaw: 0.8,
            mesh_pitch: 0.45,
            mesh_dist: 120.0,
            mesh_status: String::new(),
            mesh_dirty: false,
            mesh_drag: None,
            mesh_rev: 1,
            mesh_tex: None,
            light: sprite_light::demo(),
            light_normal: None,
            light_settings: sprite_light::Settings::default(),
            light_path: String::new(),
            light_status: String::new(),
            light_rev: 1,
            light_tex: None,
            print: crate::studios::print::PrintRoom::default(),
        }
    }
}

const EXAMPLE: &str = "units(\"mm\")\npeca = box(80, 60, 12)\n  | bevel(top_rim, 3)\n  | cut(cyl(8, 20), at=(0, 0, 0))\n  | mat(\"azul\", color=(0.61, 0.83, 0.92), metallic=0.2, roughness=0.35)\n";

fn forma_command(forma: &std::path::Path, src: &std::path::Path, out: &std::path::Path, preview: &std::path::Path) -> std::process::Command {
    let mut c = techne_core::util::command(forma);
    c.args(["eval", "--strict", "--out"]).arg(out).args(["--render"]).arg(preview).args(["--view", "quad", "--size", "720"]).arg(src);
    c
}

#[derive(Clone, Copy)]
struct Cam {
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    fwd: Vec3,
    f: f32,
}

impl Cam {
    fn new(target: Vec3, yaw: f32, pitch: f32, dist: f32) -> Cam {
        let offset = Vec3::new(dist * pitch.cos() * yaw.sin(), dist * pitch.sin(), dist * pitch.cos() * yaw.cos());
        let eye = target.add(offset);
        let fwd = target.sub(eye).normalized();
        let world_up = if fwd.y.abs() > 0.98 { Vec3::new(0.0, 0.0, 1.0) } else { Vec3::new(0.0, 1.0, 0.0) };
        let right = fwd.cross(world_up).normalized();
        let up = right.cross(fwd).normalized();
        Cam { eye, right, up, fwd, f: 2.414 }
    }

    fn project(&self, p: Vec3, rect: egui::Rect) -> Option<(egui::Pos2, f32)> {
        let d = p.sub(self.eye);
        let z = d.dot(self.fwd);
        if z < 0.01 { return None; }
        let x = d.dot(self.right);
        let y = d.dot(self.up);
        let s = rect.height() * 0.5 * self.f;
        Some((egui::pos2(rect.center().x + x / z * s, rect.center().y - y / z * s), z))
    }
}

fn center_of(m: &Mesh) -> Vec3 {
    let (lo, hi) = m.bounds();
    lo.add(hi).mul(0.5)
}

fn selected_verts(m: &Mesh, sel: &HashSet<u32>) -> HashSet<u32> {
    if sel.is_empty() { (0..m.verts.len() as u32).collect() } else { sel.clone() }
}

fn color_edit(ui: &mut egui::Ui, rgba: &mut [f32; 4]) -> bool {
    let mut c = egui::Color32::from_rgba_unmultiplied((rgba[0] * 255.0) as u8, (rgba[1] * 255.0) as u8, (rgba[2] * 255.0) as u8, (rgba[3] * 255.0) as u8);
    let r = ui.color_edit_button_srgba(&mut c);
    if r.changed() {
        let p = c.to_srgba_unmultiplied();
        *rgba = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, p[3] as f32 / 255.0];
    }
    r.changed()
}

fn dist_to_segment(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let ab = b - a;
    let l = ab.length_sq();
    if l < 1e-6 { return p.distance(a); }
    let t = ((p - a).dot(ab) / l).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn point_in_poly(p: egui::Pos2, poly: &[egui::Pos2]) -> bool {
    let mut inside = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y).max(1e-6) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

impl Visual {
    fn frame_mesh(&mut self) {
        let (lo, hi) = self.mesh.bounds();
        let d = hi.sub(lo).len().max(10.0);
        self.mesh_dist = d * 2.2;
        self.mesh_yaw = 0.8;
        self.mesh_pitch = 0.45;
    }

    pub fn refresh(&mut self, root: &std::path::Path) {
        self.opencode = opencode::Config::load(root);
        self.boards = techne_core::vault::list(root)
            .into_iter()
            .filter(|e| !e.folder)
            .map(|e| e.path)
            .filter(|p| p.to_lowercase().ends_with(".storyboard"))
            .collect();
        self.boards.sort_by_key(|p| p.to_lowercase());
    }

    pub fn open(&mut self, root: &std::path::Path, rel: &str) -> Result<(), String> {
        let board = crate::board_ui::BoardEditor::open(rel, abs(root, rel))?;
        self.path = Some(rel.to_string());
        self.board = Some(board);
        Ok(())
    }

    pub fn create(&mut self, root: &std::path::Path, rel: &str) -> Result<(), String> {
        let board = crate::board_ui::BoardEditor::create(rel, abs(root, rel), "animatic", 1920, 1080)?;
        self.path = Some(rel.to_string());
        self.board = Some(board);
        if !self.boards.iter().any(|b| b == rel) {
            self.boards.push(rel.to_string());
            self.boards.sort_by_key(|p| p.to_lowercase());
        }
        Ok(())
    }

    pub fn save(&mut self) {
        if let Some(b) = self.board.as_mut() {
            if b.dirty {
                b.save();
            }
        }
    }

    pub fn title(&self) -> String {
        let Some(p) = &self.path else { return "nenhum storyboard".into() };
        let name = p.rsplit('/').next().unwrap_or(p);
        name.strip_suffix(".storyboard").unwrap_or(name).to_string()
    }

    fn forma() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("TECHNE_FORMA").map(PathBuf::from).filter(|p| p.is_file()) {
            return Some(p);
        }
        let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
        if let Some(home) = dirs::home_dir() {
            dirs.push(home.join(".local/bin"));
            dirs.push(home.join(".cargo/bin"));
        }
        dirs.into_iter().map(|d| d.join("forma")).find(|p| p.is_file())
    }

    fn run_model(&mut self, root: &std::path::Path) {
        if self.model_job.is_some() {
            return;
        }
        let Some(forma) = Self::forma() else {
            self.model_log = "O forma não está instalado. Instale o CLI do Forma (o motor de modelagem 3D) ou aponte TECHNE_FORMA para ele.".into();
            return;
        };
        let name = if self.model_name.trim().is_empty() { "peça" } else { self.model_name.trim() };
        let slug = techne_core::techne::slug(name);
        let src_rel = format!("Modelos/{slug}.forma");
        let glb_rel = format!("Modelos/{slug}.glb");
        let src = root.join(&src_rel);
        if let Some(dir) = src.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&src, &self.model_src) {
            self.model_log = format!("Não consegui salvar o .forma: {e}");
            return;
        }
        let out = root.join(&glb_rel);
        let preview = std::env::temp_dir().join(format!("techne-forma-{}-{}.png", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)));
        let (tx, rx) = mpsc::channel();
        let (src2, out2, prev2) = (src.clone(), out.clone(), preview.clone());
        let rel2 = glb_rel.clone();
        std::thread::spawn(move || {
            let o = forma_command(&forma, &src2, &out2, &prev2).output();
            let r = match o {
                Ok(o) => {
                    let log = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
                    if o.status.success() { Ok((rel2, prev2, log)) } else { Err(format!("O Forma recusou o modelo:\n{log}")) }
                }
                Err(e) => Err(format!("Não consegui rodar o Forma: {e}")),
            };
            let _ = tx.send(r);
        });
        self.model_job = Some(rx);
        self.model_log = "Renderizando…".into();
    }

    fn run_opencode(&mut self, root: &std::path::Path) {
        if self.opencode_job.is_some() {
            return;
        }
        let prompt = self.opencode_prompt.trim().to_string();
        if prompt.is_empty() {
            self.opencode_status = "Descreva o modelo primeiro.".into();
            return;
        }
        if let Err(e) = self.opencode.save(root) {
            self.opencode_status = e;
            return;
        }
        let cfg = self.opencode.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(opencode::generate(&cfg, &prompt));
        });
        self.opencode_job = Some(rx);
        self.opencode_status = "Consultando o OpenCode…".into();
    }

    /// Returns true when a new Forma script arrived and can be rendered.
    fn poll_opencode(&mut self, ctx: &egui::Context) -> bool {
        let Some(rx) = &self.opencode_job else { return false };
        match rx.try_recv() {
            Ok(Ok(code)) => {
                self.opencode_job = None;
                self.model_src = code;
                self.opencode_status = "Código recebido do OpenCode; renderizando com o Forma…".into();
                true
            }
            Ok(Err(e)) => {
                self.opencode_job = None;
                self.opencode_status = e;
                false
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.opencode_job = None;
                self.opencode_status = "O OpenCode terminou sem resposta.".into();
                false
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
                false
            }
        }
    }

    fn poll_model(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.model_job else { return };
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.model_log = "O Forma terminou sem resposta.".into();
                self.model_job = None;
                return;
            }
        };
        self.model_job = None;
        match r {
            Ok((rel, png, log)) => {
                self.model_rel = Some(rel.clone());
                self.model_done = true;
                self.model_log = if log.trim().is_empty() { format!("Modelo salvo: {rel}") } else { log };
                if let Ok(img) = image::open(&png) {
                    let img = img.thumbnail(900, 900).to_rgba8();
                    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                    self.model_preview = Some((png.to_string_lossy().into_owned(), ctx.load_texture("techne-forma-preview", ci, egui::TextureOptions::LINEAR)));
                }
            }
            Err(e) => self.model_log = e,
        }
    }
}

fn abs(root: &std::path::Path, rel: &str) -> std::path::PathBuf {
    let mut p = root.to_path_buf();
    for part in rel.split('/').filter(|s| !s.is_empty()) {
        p.push(part);
    }
    p
}

impl Visual {
    pub(crate) fn mesh_save(&mut self, root: &std::path::Path) -> bool {
        if !self.mesh_dirty {
            return false;
        }
        let name = if self.mesh_name.trim().is_empty() { "peça" } else { self.mesh_name.trim() };
        let rel = self.mesh_rel.clone().unwrap_or_else(|| format!("Modelos/{}.obj", techne_core::techne::slug(name)));
        let abs = root.join(&rel);
        if let Some(d) = abs.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        match std::fs::write(&abs, self.mesh.to_obj(name)) {
            Ok(()) => {
                self.mesh_rel = Some(rel.clone());
                self.mesh_dirty = false;
                self.mesh_status = format!("Malha salva em {rel}.");
                true
            }
            Err(e) => {
                self.mesh_status = format!("Não consegui salvar a malha: {e}");
                false
            }
        }
    }

    fn mesh_import(&mut self, path: &std::path::Path) {
        match std::fs::read_to_string(path) {
            Ok(text) => match Mesh::from_obj(&text) {
                Ok(m) => {
                    self.mesh = m;
                    self.mesh_name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "peça".into());
                    self.mesh_rel = None;
                    self.mesh_sel.clear();
                    self.mesh_faces.clear();
                    self.mesh_dirty = false;
                    self.mesh_rev += 1;
                    self.frame_mesh();
                    self.mesh_status = format!("Importado: {}", path.display());
                }
                Err(e) => self.mesh_status = e,
            },
            Err(e) => self.mesh_status = format!("{e}"),
        }
    }
}

impl App {
    /// The visual studio screen. Returns false when the studio should close
    /// (a note, an image mode or another screen takes over).
    pub(crate) fn visual_ui(&mut self, st: &mut Studio, ui: &mut egui::Ui) -> bool {
        let p = self.palette;
        let act = header(self, st, ui, "visual studio", "imagens, storyboard, modelagem 3D e renda");
        if act.back {
            st.kind = crate::studios::Kind::Home;
            return true;
        }
        if act.notes {
            return false;
        }
        ui.add_space(6.0);
        let tabs = [
            (crate::icons::IMAGES, "estúdio", Tab::Studio),
            (crate::icons::SHAPES, "modelagem 3D", Tab::Model),
            (crate::icons::SQUARE_PEN, "malha manual", Tab::Mesh),
            (crate::icons::SUN, "luz de sprite", Tab::Light),
            (crate::icons::FEATHER, "renda", Tab::Lace),
            (crate::icons::FILTER, "retícula", Tab::Print),
        ];
        let sel = tabs.iter().position(|t| t.2 == st.visual.tab).unwrap_or(0);
        let items: Vec<(&str, &str)> = tabs.iter().map(|t| (t.0, t.1)).collect();
        if let Some(i) = crate::kit::tabs(ui, &items, sel, p) {
            st.visual.tab = tabs[i].2;
        }
        crate::kit::rule(ui, p);
        if st.visual.tab == Tab::Print {
            self.visual_print(st, ui);
            return true;
        }
        if st.visual.tab == Tab::Model {
            self.visual_model(st, ui);
            return true;
        }
        if st.visual.tab == Tab::Mesh {
            self.visual_mesh(st, ui);
            return true;
        }
        if st.visual.tab == Tab::Light {
            self.visual_light(st, ui);
            return true;
        }
        if st.visual.tab == Tab::Lace {
            self.visual_lace(st, ui);
            return true;
        }
        let mut pick = None;
        let mut new = false;
        let mut open_images = false;
        let mut open_tab = false;
        let mut new_drawing = false;
        let mut imported = false;
        // the controls of the two panes, on one line
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            if crate::kit::quiet(ui, Some(crate::icons::IMAGES), "modo imagem", p).on_hover_text("A biblioteca completa, com coleções e painéis").clicked() {
                open_images = true;
            }
            ui.add_space(10.0);
            let title = st.visual.title();
            ui.label(egui::RichText::new(title).font(crate::kit::medium(13.0)).color(p.text));
            egui::ComboBox::from_id_salt("visual-board")
                .width(190.0)
                .selected_text("trocar storyboard")
                .show_ui(ui, |ui| {
                    if st.visual.boards.is_empty() {
                        ui.label(egui::RichText::new("nenhum .storyboard no cofre").size(12.0).color(p.faint));
                    }
                    for b in &st.visual.boards {
                        let name = b.strip_suffix(".storyboard").unwrap_or(b);
                        if ui.selectable_label(st.visual.path.as_deref() == Some(b.as_str()), name).clicked() {
                            pick = Some(b.clone());
                        }
                    }
                });
            if crate::kit::quiet(ui, Some(crate::icons::PLUS), "novo storyboard", p).clicked() {
                new = true;
            }
            if crate::kit::quiet(ui, Some(crate::icons::SQUARE_PEN), "novo desenho", p).on_hover_text("Um quadro Excalidraw no cofre").clicked() {
                new_drawing = true;
            }
            if crate::kit::quiet(ui, Some(crate::icons::UPLOAD), ".clip", p).on_hover_text("Importar Clip Studio Paint como storyboard").clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("Clip Studio", &["clip"]).pick_file() {
                    self.new_board_from_clip(&f);
                    imported = true;
                }
            }
            if crate::kit::quiet(ui, Some(crate::icons::UPLOAD), "PSD", p).on_hover_text("Importar Photoshop como storyboard em camadas").clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("Photoshop", &["psd", "psb"]).pick_file() {
                    self.new_board_from_psd(&f);
                    imported = true;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if st.visual.board.is_some() && crate::kit::quiet(ui, Some(crate::icons::MAXIMIZE_2), "abrir em aba", p).clicked() {
                    open_tab = true;
                }
            });
        });
        if imported {
            return false;
        }
        if open_images {
            self.images_mode = true;
            self.journal_mode = false;
            self.tracker_mode = false;
            return false;
        }
        if new_drawing {
            st.kind = crate::studios::Kind::Home;
            self.new_board("excalidraw");
            return false;
        }
        if let Some(rel) = pick {
            self.visual_open(st, &rel);
        }
        if new {
            self.visual_new_board(st);
        }
        if open_tab {
            if let Some(rel) = st.visual.path.clone() {
                st.visual.save();
                st.visual.board = None;
                self.open(&rel, true);
                return false;
            }
        }
        // the divider and the two panes
        let body_top = ui.cursor().top() + 6.0;
        let full = ui.max_rect();
        let body = egui::Rect::from_min_max(egui::pos2(full.left(), body_top), full.max);
        let mut split = if st.visual.split <= 0.0 { 0.42 } else { st.visual.split };
        let sx = body.left() + body.width() * split;
        let handle = egui::Rect::from_x_y_ranges((sx - 5.0)..=(sx + 5.0), body.y_range());
        let resp = ui.interact(handle, egui::Id::new("visual-split"), egui::Sense::drag());
        if resp.dragged() {
            if let Some(x) = ui.ctx().pointer_latest_pos().map(|p| p.x) {
                split = ((x - body.left()) / body.width()).clamp(0.28, 0.72);
                st.visual.split = split;
            }
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let sx = body.left() + body.width() * split;
        let left = egui::Rect::from_min_max(body.min, egui::pos2(sx - 4.0, body.max.y));
        let right = egui::Rect::from_min_max(egui::pos2(sx + 4.0, body.min.y), body.max);
        ui.painter().vline(sx, body.y_range(), egui::Stroke::new(1.0_f32, p.border));
        ui.scope_builder(egui::UiBuilder::new().max_rect(left.shrink(8.0)), |ui| self.visual_images(st, ui));
        ui.scope_builder(egui::UiBuilder::new().max_rect(right.shrink(8.0)), |ui| self.visual_board(st, ui));
        true
    }


    fn visual_mesh(&mut self, st: &mut Studio, ui: &mut egui::Ui) {
        let p = self.palette;
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else { return };
        let mut op: Option<MeshTool> = None;
        ui.horizontal(|ui| {
            ui.add_space(2.0);
            crate::studios::chrome::menu(ui, "arquivo", p, |ui| {
                if crate::kit::menu_item(ui, crate::icons::SHAPES, "novo cubo", p) {
                    st.visual.mesh = Mesh::cube(40.0);
                    st.visual.mesh_sel.clear();
                    st.visual.mesh_faces.clear();
                    st.visual.mesh_rel = None;
                    st.visual.mesh_dirty = false;
                    st.visual.mesh_rev += 1;
                    st.visual.frame_mesh();
                    ui.close();
                }
                crate::kit::menu_sep(ui, p);
                if crate::kit::menu_item(ui, crate::icons::UPLOAD, "importar .obj", p) {
                    if let Some(f) = rfd::FileDialog::new().add_filter("OBJ", &["obj"]).pick_file() { st.visual.mesh_import(&f); }
                    ui.close();
                }
                if crate::kit::menu_item(ui, crate::icons::DOWNLOAD, "exportar .obj", p) {
                    st.visual.mesh_save(&root);
                    if let Some(v) = self.vault.as_mut() { v.rescan(); }
                    ui.close();
                }
                crate::kit::menu_sep(ui, p);
                if crate::kit::menu_item(ui, crate::icons::SAVE, "salvar .tmodel", p) {
                    let content = serde_json::json!({ "mesh": st.visual.mesh, "source_forma": st.visual.model_src });
                    let mut pkg = Package::new(NativeKind::Model, &st.visual.mesh_name, content);
                    let src = st.visual.mesh_rel.clone().unwrap_or_default();
                    pkg = pkg.with_source(&src);
                    let rel = format!("Modelos/{}.tmodel", techne_core::techne::slug(&st.visual.mesh_name));
                    match pkg.save(&root.join(&rel)) {
                        Ok(()) => { st.visual.mesh_rel = Some(rel.clone()); st.visual.mesh_status = format!("Salvo em {rel}"); st.visual.mesh_dirty = false; }
                        Err(e) => st.visual.mesh_status = e,
                    }
                    if let Some(v) = self.vault.as_mut() { v.rescan(); }
                    ui.close();
                }
                if crate::kit::menu_item(ui, crate::icons::FOLDER_OPEN, "abrir .tmodel", p) {
                    if let Some(f) = rfd::FileDialog::new().add_filter("Techne model", &["tmodel"]).pick_file() {
                        match Package::load(&f).and_then(|p| serde_json::from_value::<Mesh>(p.content.get("mesh").cloned().unwrap_or_default()).map_err(|e| e.to_string())) {
                            Ok(m) => {
                                st.visual.mesh = m;
                                st.visual.mesh_name = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "peça".into());
                                st.visual.mesh_rel = f.strip_prefix(&root).ok().map(|p| p.to_string_lossy().replace('\\', "/"));
                                st.visual.mesh_sel.clear();
                                st.visual.mesh_faces.clear();
                                st.visual.mesh_dirty = false;
                                st.visual.mesh_rev += 1;
                                st.visual.frame_mesh();
                                st.visual.mesh_status = format!("Aberto: {}", f.display());
                            }
                            Err(e) => st.visual.mesh_status = e,
                        }
                    }
                    ui.close();
                }
            });
            crate::studios::chrome::menu(ui, "malha", p, |ui| {
                if crate::kit::menu_item(ui, crate::icons::MOVE_UP_RIGHT, "extrudar faces", p) { op = Some(MeshTool::Extrude); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::SQUARE, "inset", p) { op = Some(MeshTool::Inset); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::GRID_2X2, "subdividir", p) { op = Some(MeshTool::Subdivide); ui.close(); }
                crate::kit::menu_sep(ui, p);
                if crate::kit::menu_item(ui, crate::icons::X, "limpar seleção", p) { st.visual.mesh_sel.clear(); st.visual.mesh_faces.clear(); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::TRASH_2, "apagar faces", p) {
                    if !st.visual.mesh_faces.is_empty() {
                        let f = st.visual.mesh_faces.clone();
                        st.visual.mesh.delete_faces(&f);
                        st.visual.mesh_faces.clear();
                        st.visual.mesh_sel.clear();
                        st.visual.mesh_dirty = true;
                        st.visual.mesh_rev += 1;
                    }
                    ui.close();
                }
            });
            crate::studios::chrome::menu(ui, "ver", p, |ui| {
                if crate::kit::menu_item(ui, crate::icons::TARGET, "enquadrar", p) { st.visual.frame_mesh(); ui.close(); }
                if crate::kit::menu_check(ui, st.visual.mesh_edit, "modo edição", p) { st.visual.mesh_edit = !st.visual.mesh_edit; ui.close(); }
            });
            let mode = if st.visual.mesh_edit { "editar" } else { "objeto" };
            egui::ComboBox::from_id_salt("mesh-mode").width(82.0).selected_text(mode).show_ui(ui, |ui| {
                if ui.selectable_label(!st.visual.mesh_edit, "objeto").clicked() { st.visual.mesh_edit = false; st.visual.mesh_tool = MeshTool::Select; }
                if ui.selectable_label(st.visual.mesh_edit, "editar").clicked() { st.visual.mesh_edit = true; }
            });
            if st.visual.mesh_edit {
                ui.separator();
                for (mode, glyph, label) in [(SelectMode::Vertex, crate::icons::DOT, "1"), (SelectMode::Edge, crate::icons::SLASH, "2"), (SelectMode::Face, crate::icons::SQUARE, "3")] {
                    if crate::kit::chip(ui, Some(glyph), label, st.visual.mesh_select == mode, p).clicked() { st.visual.mesh_select = mode; }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                if crate::kit::quiet(ui, Some(crate::icons::TARGET), "enquadrar", p).clicked() { st.visual.frame_mesh(); }
                if !st.visual.mesh_status.is_empty() {
                    ui.label(egui::RichText::new(&st.visual.mesh_status).size(10.0).color(p.muted));
                }
            });
        });
        crate::kit::hairline(ui, p);

        let full = ui.available_rect_before_wrap();
        let status_h = 20.0;
        let body = egui::Rect::from_min_max(full.min, egui::pos2(full.max.x, (full.max.y - status_h).max(full.min.y + 120.0)));
        let side_w = 260.0;
        let rail_w = 38.0;
        let rail = egui::Rect::from_min_max(body.min, egui::pos2(body.min.x + rail_w, body.max.y));
        let view = egui::Rect::from_min_max(egui::pos2(rail.max.x + 4.0, body.min.y), egui::pos2((body.max.x - side_w - 6.0).max(rail.max.x + 160.0), body.max.y));
        let side = egui::Rect::from_min_max(egui::pos2(view.max.x + 6.0, body.min.y), body.max);
        ui.painter().vline(rail.max.x + 2.0, body.y_range(), egui::Stroke::new(1.0_f32, p.border));
        ui.painter().vline(view.max.x + 3.0, body.y_range(), egui::Stroke::new(1.0_f32, p.border));
        let active = match st.visual.mesh_tool { MeshTool::Select => 0, MeshTool::Move => 1, MeshTool::Rotate => 2, MeshTool::Scale => 3, MeshTool::Extrude => 4, MeshTool::Inset => 5, MeshTool::Subdivide => 6 };
        let mut rail_click = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(rail), |ui| {
            rail_click = crate::studios::chrome::tool_rail(ui, &[
                (crate::icons::MOUSE_POINTER_2, "selecionar"),
                (crate::icons::MOVE, "mover"),
                (crate::icons::ROTATE_CW, "girar"),
                (crate::icons::SCALING, "escalar"),
                (crate::icons::MOVE_UP_RIGHT, "extrudar"),
                (crate::icons::SQUARE, "inset"),
                (crate::icons::GRID_2X2, "subdividir"),
            ], Some(active), p);
        });
        if let Some(i) = rail_click {
            let t = match i { 1 => MeshTool::Move, 2 => MeshTool::Rotate, 3 => MeshTool::Scale, 4 => MeshTool::Extrude, 5 => MeshTool::Inset, 6 => MeshTool::Subdivide, _ => MeshTool::Select };
            st.visual.mesh_tool = t;
            if matches!(t, MeshTool::Extrude | MeshTool::Inset | MeshTool::Subdivide) { op = Some(t); }
        }
        // the tool acts on the frame it is chosen, before the rasterizer
        if let Some(t) = op {
            let faces: HashSet<usize> = if st.visual.mesh_faces.is_empty() { (0..st.visual.mesh.faces.len()).collect() } else { st.visual.mesh_faces.clone() };
            if !faces.is_empty() {
                match t {
                    MeshTool::Extrude => {
                        let out = st.visual.mesh.extrude(&faces, 6.0);
                        st.visual.mesh_faces = out.iter().copied().collect();
                        st.visual.mesh_sel = st.visual.mesh.verts_of_faces(&st.visual.mesh_faces);
                        st.visual.mesh_tool = MeshTool::Move;
                    }
                    MeshTool::Inset => {
                        let out = st.visual.mesh.inset(&faces, 0.18);
                        st.visual.mesh_faces = out.iter().copied().collect();
                        st.visual.mesh_sel = st.visual.mesh.verts_of_faces(&st.visual.mesh_faces);
                        st.visual.mesh_tool = MeshTool::Move;
                    }
                    MeshTool::Subdivide => {
                        let out = st.visual.mesh.subdivide(&faces);
                        st.visual.mesh_faces = out.iter().copied().collect();
                        st.visual.mesh_sel = st.visual.mesh.verts_of_faces(&st.visual.mesh_faces);
                    }
                    _ => {}
                }
                st.visual.mesh_dirty = true;
                st.visual.mesh_rev += 1;
                st.visual.mesh_tool = if matches!(t, MeshTool::Subdivide) { MeshTool::Select } else { st.visual.mesh_tool };
            }
        }
        let srect = egui::Rect::from_min_max(egui::pos2(full.min.x, full.max.y - status_h), full.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(srect), |ui| {
            let left = format!("{} vértices · {} faces · {} selecionados · {} faces", st.visual.mesh.verts.len(), st.visual.mesh.faces.len(), st.visual.mesh_sel.len(), st.visual.mesh_faces.len());
            let right = format!("{:.1} m · órbita: botão direito · zoom: roda · {}", if st.visual.mesh_edit { "editar" } else { "objeto" }, match st.visual.mesh_select { SelectMode::Vertex => "vértice", SelectMode::Edge => "aresta", SelectMode::Face => "face" });
            crate::studios::chrome::status_bar(ui, &left, &right, p);
        });
        let resp = ui.interact(view, egui::Id::new("visual-mesh-view"), egui::Sense::click_and_drag());
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.0 {
                st.visual.mesh_dist = (st.visual.mesh_dist * (1.0 - scroll * 0.0015)).clamp(2.0, 5000.0);
            }
        }
        if resp.dragged_by(egui::PointerButton::Secondary) {
            let d = resp.drag_delta();
            st.visual.mesh_yaw -= d.x * 0.01;
            st.visual.mesh_pitch = (st.visual.mesh_pitch + d.y * 0.01).clamp(-1.45, 1.45);
        }
        let target = center_of(&st.visual.mesh);
        let cam = Cam::new(target, st.visual.mesh_yaw, st.visual.mesh_pitch, st.visual.mesh_dist);
        ui.painter().rect_filled(view, 4.0, p.code_bg);
        // tinyrenderer-style software rasterizer
        let (w, h) = ((view.width() * ui.ctx().pixels_per_point()).round().clamp(64.0, 1600.0) as u32, (view.height() * ui.ctx().pixels_per_point()).round().clamp(64.0, 1600.0) as u32);
        let key = (st.visual.mesh_rev, [st.visual.mesh_yaw.to_bits(), st.visual.mesh_pitch.to_bits(), st.visual.mesh_dist.to_bits(), w, h]);
        if st.visual.mesh_tex.as_ref().is_none_or(|(r, sig, _)| *r != key.0 || *sig != key.1) {
            let bg = p.code_bg;
            let mut opts = raster::Options::default();
            opts.background = [bg.r() as f32 / 255.0, bg.g() as f32 / 255.0, bg.b() as f32 / 255.0, 1.0];
            opts.selected_faces = st.visual.mesh_faces.clone();
            opts.base_color = [0.46, 0.60, 0.70];
            opts.selected_color = [p.accent_strong.r() as f32 / 255.0, p.accent_strong.g() as f32 / 255.0, p.accent_strong.b() as f32 / 255.0];
            let cam = raster::Camera { target, yaw: st.visual.mesh_yaw, pitch: st.visual.mesh_pitch, distance: st.visual.mesh_dist, fov: 0.785 };
            let img = raster::render(&st.visual.mesh, &cam, w, h, &opts);
            let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img);
            let tex = ui.ctx().load_texture("mesh-raster", ci, egui::TextureOptions::LINEAR);
            st.visual.mesh_tex = Some((key.0, key.1, tex));
        }
        if let Some((_, _, tex)) = &st.visual.mesh_tex {
            ui.painter().add(egui::epaint::RectShape::filled(view, 4.0, egui::Color32::WHITE).with_texture(tex.id(), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))));
        }
        // wireframe and selected vertices
        let mut edges: HashSet<(u32, u32)> = HashSet::new();
        for f in &st.visual.mesh.faces {
            for i in 0..f.len() { let a = f[i]; let b = f[(i + 1) % f.len()]; edges.insert((a.min(b), a.max(b))); }
        }
        for (a, b) in &edges {
            if let (Some(pa), Some(pb)) = (cam.project(st.visual.mesh.verts[*a as usize], view), cam.project(st.visual.mesh.verts[*b as usize], view)) {
                let sel = st.visual.mesh_edit && st.visual.mesh_sel.contains(a) && st.visual.mesh_sel.contains(b);
                ui.painter().line_segment([pa.0, pb.0], egui::Stroke::new(if sel { 1.8 } else { 0.7_f32 }, if sel { p.accent_strong } else { p.muted }));
            }
        }
        if st.visual.mesh_edit {
            for (i, v) in st.visual.mesh.verts.iter().enumerate() {
                if let Some((pt, _)) = cam.project(*v, view) {
                    let sel = st.visual.mesh_sel.contains(&(i as u32));
                    let r = if sel { 4.0 } else { 2.5 };
                    ui.painter().circle_filled(pt, r, if sel { p.accent_strong } else { p.text });
                }
            }
        }
        // picking
        if resp.clicked() && st.visual.mesh_tool == MeshTool::Select {
            if let Some(pos) = resp.interact_pointer_pos() {
                let shift = ui.input(|i| i.modifiers.shift);
                if !st.visual.mesh_edit {
                    st.visual.mesh_sel = (0..st.visual.mesh.verts.len() as u32).collect();
                    st.visual.mesh_faces = (0..st.visual.mesh.faces.len()).collect();
                } else {
                    match st.visual.mesh_select {
                        SelectMode::Vertex => {
                            let mut best: Option<(f32, u32)> = None;
                            for (i, v) in st.visual.mesh.verts.iter().enumerate() {
                                if let Some((pt, _)) = cam.project(*v, view) {
                                    let d = pt.distance(pos);
                                    if d < 9.0 && best.is_none_or(|(bd, _)| d < bd) { best = Some((d, i as u32)); }
                                }
                            }
                            if let Some((_, i)) = best {
                                if !shift { st.visual.mesh_sel.clear(); }
                                if shift && st.visual.mesh_sel.contains(&i) { st.visual.mesh_sel.remove(&i); } else { st.visual.mesh_sel.insert(i); }
                                st.visual.mesh_rev += 1;
                            } else if !shift { st.visual.mesh_sel.clear(); st.visual.mesh_rev += 1; }
                        }
                        SelectMode::Edge => {
                            let mut best: Option<(f32, u32, u32)> = None;
                            for (a, b) in &edges {
                                if let (Some(pa), Some(pb)) = (cam.project(st.visual.mesh.verts[*a as usize], view), cam.project(st.visual.mesh.verts[*b as usize], view)) {
                                    let d = dist_to_segment(pos, pa.0, pb.0);
                                    if d < 8.0 && best.is_none_or(|(bd, _, _)| d < bd) { best = Some((d, *a, *b)); }
                                }
                            }
                            if let Some((_, a, b)) = best {
                                if !shift { st.visual.mesh_sel.clear(); }
                                if shift && st.visual.mesh_sel.contains(&a) { st.visual.mesh_sel.remove(&a); } else { st.visual.mesh_sel.insert(a); }
                                if shift && st.visual.mesh_sel.contains(&b) { st.visual.mesh_sel.remove(&b); } else { st.visual.mesh_sel.insert(b); }
                                st.visual.mesh_rev += 1;
                            } else if !shift { st.visual.mesh_sel.clear(); st.visual.mesh_rev += 1; }
                        }
                        SelectMode::Face => {
                            let mut best: Option<(f32, usize, Vec<egui::Pos2>, Vec<u32>)> = None;
                            for (fi, f) in st.visual.mesh.faces.iter().enumerate() {
                                let mut pts = Vec::new();
                                let mut dep = 0.0;
                                let mut ok = true;
                                for i in f {
                                    match cam.project(st.visual.mesh.verts[*i as usize], view) {
                                        Some((pt, z)) => { pts.push(pt); dep += z; }
                                        None => { ok = false; break; }
                                    }
                                }
                                if ok && point_in_poly(pos, &pts) && best.as_ref().is_none_or(|(bd, _, _, _)| dep < *bd) {
                                    best = Some((dep, fi, pts, f.clone()));
                                }
                            }
                            if let Some((_, fi, _, verts)) = best {
                                if !shift { st.visual.mesh_faces.clear(); st.visual.mesh_sel.clear(); }
                                if shift && st.visual.mesh_faces.contains(&fi) { st.visual.mesh_faces.remove(&fi); } else { st.visual.mesh_faces.insert(fi); }
                                st.visual.mesh_sel.extend(verts);
                                st.visual.mesh_rev += 1;
                            } else if !shift { st.visual.mesh_faces.clear(); st.visual.mesh_sel.clear(); st.visual.mesh_rev += 1; }
                        }
                    }
                }
            }
        }
        // drag transform from the stored original
        if resp.drag_started() && matches!(st.visual.mesh_tool, MeshTool::Move | MeshTool::Rotate | MeshTool::Scale) {
            let sel = selected_verts(&st.visual.mesh, &st.visual.mesh_sel);
            if !sel.is_empty() {
                st.visual.mesh_drag = Some(MeshDrag { start: resp.interact_pointer_pos().unwrap_or(view.center()), original: st.visual.mesh.verts.clone(), sel });
            }
        }
        if resp.dragged() && st.visual.mesh_drag.is_some() && !resp.dragged_by(egui::PointerButton::Secondary) {
            let delta = resp.drag_delta();
            let drag = st.visual.mesh_drag.as_ref().unwrap();
            st.visual.mesh.verts = drag.original.clone();
            let sel = drag.sel.clone();
            match st.visual.mesh_tool {
                MeshTool::Move => {
                    let s = st.visual.mesh_dist * 2.0 / view.height().max(1.0);
                    st.visual.mesh.translate(&sel, cam.right.mul(delta.x * s).add(cam.up.mul(-delta.y * s)));
                }
                MeshTool::Rotate => {
                    let c = st.visual.mesh.centroid(&sel);
                    st.visual.mesh.rotate(&sel, c, Vec3::new(0.0, 1.0, 0.0), delta.x * 0.01);
                }
                MeshTool::Scale => {
                    let c = st.visual.mesh.centroid(&sel);
                    st.visual.mesh.scale(&sel, c, (1.0 + delta.x * 0.01).clamp(0.05, 20.0));
                }
                _ => {}
            }
            st.visual.mesh_dirty = true;
            st.visual.mesh_rev += 1;
        }
        if resp.drag_stopped() {
            st.visual.mesh_drag = None;
        }
        // side panel
        ui.scope_builder(egui::UiBuilder::new().max_rect(side.shrink2(egui::vec2(2.0, 6.0))), |ui| {
            crate::studios::chrome::panel_head(ui, Some(crate::icons::SHAPES), "item", p);
            ui.add(egui::TextEdit::singleline(&mut st.visual.mesh_name).desired_width(f32::INFINITY));
            ui.label(egui::RichText::new(format!("{} vértices · {} faces · {} selecionados", st.visual.mesh.verts.len(), st.visual.mesh.faces.len(), st.visual.mesh_sel.len())).size(10.5).color(p.faint));
            ui.add_space(6.0);
            crate::studios::chrome::panel_head(ui, Some(crate::icons::ORBIT), "vista", p);
            crate::kit::section(ui, "câmera", p);
            ui.add(egui::Slider::new(&mut st.visual.mesh_yaw, -3.1..=3.1).text("yaw"));
            ui.add(egui::Slider::new(&mut st.visual.mesh_pitch, -1.4..=1.4).text("pitch"));
            ui.add(egui::Slider::new(&mut st.visual.mesh_dist, 5.0..=3000.0).text("distância"));
            ui.add_space(6.0);
            if st.visual.mesh_dirty {
                if crate::kit::primary(ui, "salvar malha", p).clicked() {
                    st.visual.mesh_save(&root);
                    if let Some(v) = self.vault.as_mut() { v.rescan(); }
                }
            }
            if st.visual.mesh_edit {
                if crate::kit::button(ui, Some(crate::icons::TRASH_2), "apagar faces", p).clicked() {
                    if !st.visual.mesh_faces.is_empty() {
                        let f = st.visual.mesh_faces.clone();
                        st.visual.mesh.delete_faces(&f);
                        st.visual.mesh_faces.clear();
                        st.visual.mesh_sel.clear();
                        st.visual.mesh_dirty = true;
                        st.visual.mesh_rev += 1;
                    }
                }
                if crate::kit::quiet(ui, Some(crate::icons::X), "limpar seleção", p).clicked() {
                    st.visual.mesh_sel.clear();
                    st.visual.mesh_faces.clear();
                }
            }
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Inspirado no edit mode do Blender: selecione vértices, arestas ou faces e use extrudar, inset e subdividir. Botão direito gira a câmera; a roda aproxima. O export é OBJ (o Forma converte para GLB se quiser).").size(10.5).color(p.faint));
        });
    }


    fn visual_light(&mut self, st: &mut Studio, ui: &mut egui::Ui) {
        let p = self.palette;
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else { return };
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            if crate::kit::quiet(ui, Some(crate::icons::UPLOAD), "sprite…", p).clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("imagens", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                    match sprite_light::Sprite::load(&f) {
                        Ok(s) => {
                            st.visual.light = s;
                            st.visual.light_normal = None;
                            st.visual.light_path = f.to_string_lossy().into_owned();
                            st.visual.light_status = format!("Sprite: {}", f.display());
                            st.visual.light_rev += 1;
                        }
                        Err(e) => st.visual.light_status = e,
                    }
                }
            }
            if crate::kit::quiet(ui, Some(crate::icons::LAYERS), "normal map…", p).clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("normal map", &["png", "jpg", "jpeg"]).pick_file() {
                    match sprite_light::Sprite::load(&f) {
                        Ok(n) if n.width == st.visual.light.width && n.height == st.visual.light.height => {
                            st.visual.light_normal = Some(n);
                            st.visual.light_status = format!("Normal map: {}", f.display());
                            st.visual.light_rev += 1;
                        }
                        Ok(_) => st.visual.light_status = "O normal map precisa ter o mesmo tamanho do sprite.".into(),
                        Err(e) => st.visual.light_status = e,
                    }
                }
            }
            if crate::kit::quiet(ui, Some(crate::icons::SUN), "exemplo", p).clicked() {
                st.visual.light = sprite_light::demo();
                st.visual.light_normal = None;
                st.visual.light_path.clear();
                st.visual.light_rev += 1;
            }
            ui.separator();
            if crate::kit::quiet(ui, Some(crate::icons::DOWNLOAD), "PNG", p).clicked() {
                let out = sprite_light::render_padded(&st.visual.light, st.visual.light_normal.as_ref(), &st.visual.light_settings, 64);
                let name = if st.visual.light_path.is_empty() { "sprite-luz".to_string() } else { PathBuf::from(&st.visual.light_path).file_stem().map(|s| format!("{}-luz", s.to_string_lossy())).unwrap_or_else(|| "sprite-luz".into()) };
                match out.save(&root.join(format!("Modelos/{name}.png"))) {
                    Ok(()) => st.visual.light_status = format!("PNG salvo em Modelos/{name}.png"),
                    Err(e) => st.visual.light_status = e,
                }
            }
            if crate::kit::quiet(ui, Some(crate::icons::LAYERS), "normal PNG", p).clicked() {
                let n = sprite_light::normal_map(&st.visual.light);
                match n.save(&root.join("Modelos/sprite-normal.png")) {
                    Ok(()) => st.visual.light_status = "Normal map salvo em Modelos/sprite-normal.png".into(),
                    Err(e) => st.visual.light_status = e,
                }
            }
            if crate::kit::quiet(ui, Some(crate::icons::CODE), "shader GLSL", p).clicked() {
                match std::fs::write(root.join("Modelos/rim-light.glsl"), sprite_light::shader_glsl()) {
                    Ok(()) => st.visual.light_status = "Shader salvo em Modelos/rim-light.glsl".into(),
                    Err(e) => st.visual.light_status = e.to_string(),
                }
            }
            if !st.visual.light_status.is_empty() {
                ui.label(egui::RichText::new(&st.visual.light_status).size(10.5).color(p.muted));
            }
        });
        crate::kit::hairline(ui, p);
        let full = ui.available_rect_before_wrap();
        let right_w = 310.0;
        let canvas = egui::Rect::from_min_max(full.min, egui::pos2((full.max.x - right_w).max(full.min.x + 200.0), full.max.y));
        let side = egui::Rect::from_min_max(egui::pos2(canvas.max.x + 8.0, full.min.y), full.max);
        ui.painter().vline(canvas.max.x + 3.0, full.y_range(), egui::Stroke::new(1.0_f32, p.border));
        // preview
        if st.visual.light_tex.as_ref().is_none_or(|(r, _)| *r != st.visual.light_rev) {
            let out = sprite_light::render_padded(&st.visual.light, st.visual.light_normal.as_ref(), &st.visual.light_settings, 64);
            let img = egui::ColorImage::from_rgba_unmultiplied([out.width as usize, out.height as usize], &out.rgba);
            let tex = ui.ctx().load_texture("sprite-light", img, egui::TextureOptions::LINEAR);
            st.visual.light_tex = Some((st.visual.light_rev, tex));
        }
        ui.painter().rect_filled(canvas, 4.0, p.code_bg);
        // checkerboard
        let cell = 14.0;
        let mut cy = canvas.top();
        let mut row = 0;
        while cy < canvas.bottom() {
            let mut cx = canvas.left();
            let mut col = 0;
            while cx < canvas.right() {
                if (row + col) % 2 == 0 {
                    ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(cx, cy), egui::vec2(cell, cell)), 0.0, crate::theme::veil(p.text, 0.035));
                }
                cx += cell;
                col += 1;
            }
            cy += cell;
            row += 1;
        }
        if let Some((_, tex)) = &st.visual.light_tex {
            let avail = canvas.shrink(24.0).size();
            let k = (avail.x / tex.size_vec2().x).min(avail.y / tex.size_vec2().y).min(2.0);
            let dst = egui::Rect::from_center_size(canvas.center(), tex.size_vec2() * k);
            ui.painter().add(egui::epaint::RectShape::filled(dst, 0.0, egui::Color32::WHITE).with_texture(tex.id(), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))));
            // light direction arrow
            let angle = st.visual.light_settings.angle;
            let a = angle.to_radians();
            let c = dst.center() + egui::vec2(a.cos(), -a.sin()) * (dst.width() * 0.34);
            let tip = egui::pos2(dst.center().x + (c.x - dst.center().x) * 1.18, dst.center().y + (c.y - dst.center().y) * 1.18);
            ui.painter().circle_filled(c, 5.0, crate::theme::veil(egui::Color32::from_rgb(0xf0, 0xd7, 0x8a), 0.9));
            ui.painter().line_segment([c, tip], egui::Stroke::new(1.2_f32, egui::Color32::from_rgb(0xf0, 0xd7, 0x8a)));
        }
        // controls
        ui.scope_builder(egui::UiBuilder::new().max_rect(side.shrink2(egui::vec2(2.0, 6.0))), |ui| {
            ui.label(egui::RichText::new("luz de sprite").font(crate::kit::medium(12.0)).color(p.text));
            let old = st.visual.light_settings.clone();
            let l = &mut st.visual.light_settings;
            crate::kit::section(ui, "luz", p);
            ui.add(egui::Slider::new(&mut l.angle, 0.0..=360.0).text("ângulo").suffix("°"));
            ui.add(egui::Slider::new(&mut l.elevation, -90.0..=90.0).text("elevação").suffix("°"));
            ui.label(egui::RichText::new("elevação negativa = luz atrás do sprite").size(9.5).color(p.faint));
            crate::kit::section(ui, "rim", p);
            ui.add(egui::Slider::new(&mut l.rim_width, 1.0..=60.0).text("largura").suffix(" px"));
            ui.add(egui::Slider::new(&mut l.intensity, 0.0..=3.0).text("intensidade"));
            let mut c = l.rim_color;
            if color_edit(ui, &mut c) { l.rim_color = c; }
            if ui.checkbox(&mut l.flip, "inverter o dot product").changed() {}
            crate::kit::section(ui, "sombra", p);
            ui.checkbox(&mut l.shadow, "projetar sombra");
            ui.add(egui::Slider::new(&mut l.shadow_offset, 0.0..=60.0).text("distância").suffix(" px"));
            ui.add(egui::Slider::new(&mut l.shadow_blur, 0.0..=40.0).text("desfoque").suffix(" px"));
            ui.add(egui::Slider::new(&mut l.shadow_opacity, 0.0..=1.0).text("opacidade"));
            ui.add_space(6.0);
            ui.label(egui::RichText::new("O rim só acende quando a luz está atrás. O normal map colorido (R=x, G=y, B=z) decide o lado; sem ele, o techne gera a direção pela silhueta. O PNG sai com sombra e transparência; o shader GLSL implementa a mesma conta.").size(10.0).color(p.faint));
            if *l != old { changed = true; }
        });
        if changed {
            st.visual.light_rev += 1;
        }
    }

    fn visual_model(&mut self, st: &mut Studio, ui: &mut egui::Ui) {
        let p = self.palette;
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else { return };
        st.visual.poll_model(ui.ctx());
        if st.visual.model_done {
            st.visual.model_done = false;
            if let Some(v) = self.vault.as_mut() {
                v.rescan();
            }
        }
        if std::env::var("TECHNE_FORMA_RUN").is_ok() && st.visual.model_preview.is_none() && st.visual.model_job.is_none() {
            st.visual.run_model(&root);
        }
        if st.visual.poll_opencode(ui.ctx()) {
            st.visual.run_model(&root);
        }
        ui.add_space(4.0);
        // OpenCode → Forma
        egui::CollapsingHeader::new(egui::RichText::new("OpenCode → Forma").size(12.0)).default_open(true).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("opencode-cli").size(10.5).color(p.faint));
                ui.add(egui::TextEdit::singleline(&mut st.visual.opencode.bin).desired_width(280.0).hint_text("detectado automaticamente"));
                ui.label(egui::RichText::new("modelo").size(10.5).color(p.faint));
                ui.add(egui::TextEdit::singleline(&mut st.visual.opencode.model).desired_width(120.0).hint_text("padrão"));
                ui.label(egui::RichText::new("agente").size(10.5).color(p.faint));
                ui.add(egui::TextEdit::singleline(&mut st.visual.opencode.agent).desired_width(90.0).hint_text("build"));
                if crate::kit::quiet(ui, Some(crate::icons::SAVE), "salvar", p).clicked() {
                    if let Err(e) = st.visual.opencode.save(&root) {
                        st.visual.opencode_status = e;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut st.visual.opencode_prompt).desired_width(480.0).hint_text("descreva a peça para o OpenCode"));
                if crate::kit::primary(ui, if st.visual.opencode_job.is_some() { "gerando…" } else { "gerar com OpenCode" }, p).clicked() && st.visual.opencode_job.is_none() {
                    st.visual.run_opencode(&root);
                }
                if !st.visual.opencode_status.is_empty() {
                    ui.label(egui::RichText::new(&st.visual.opencode_status).size(10.5).color(p.muted));
                }
            });
            let found = st.visual.opencode.binary();
            ui.label(egui::RichText::new(match &found {
                Some(p) => format!("OpenCode: {} · sem chave de API; usa o serviço que já está rodando.", p.display()),
                None => "OpenCode não encontrado: instale o app ou aponte o opencode-cli.".into(),
            }).size(9.5).color(p.faint));
        });
        let full = ui.available_rect_before_wrap();
        let left = egui::Rect::from_min_max(full.min, egui::pos2(full.min.x + (full.width() * 0.52).max(360.0), full.max.y));
        let right = egui::Rect::from_min_max(egui::pos2(left.max.x + 10.0, full.min.y), full.max);
        ui.painter().vline(left.max.x + 4.0, full.y_range(), egui::Stroke::new(1.0_f32, p.border));
        let mut run = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(left.shrink2(egui::vec2(4.0, 6.0))), |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("modelo").font(crate::kit::medium(12.0)).color(p.text));
                ui.add(egui::TextEdit::singleline(&mut st.visual.model_name).desired_width(160.0).hint_text("peça"));
                if crate::kit::primary_icon(ui, crate::icons::PLAY, "renderizar", p).clicked() && st.visual.model_job.is_none() {
                    run = true;
                }
                ui.label(egui::RichText::new("Forma · .glb + prévia").size(10.5).color(p.faint));
            });
            ui.add_space(6.0);
            let editor_h = (ui.available_height() * 0.62).max(160.0);
            egui::ScrollArea::both().id_salt("visual-forma-src").max_height(editor_h).auto_shrink([false, false]).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut st.visual.model_src).font(egui::TextStyle::Monospace).code_editor().desired_width(f32::INFINITY).desired_rows(18));
            });
            ui.add_space(6.0);
            if !st.visual.model_log.is_empty() {
                egui::ScrollArea::vertical().id_salt("visual-forma-log").max_height(100.0).show(ui, |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&st.visual.model_log).monospace().size(10.5).color(if st.visual.model_log.starts_with("O Forma recusou") || st.visual.model_log.starts_with("Não") { p.error } else { p.muted })).wrap());
                });
            }
            ui.label(egui::RichText::new("O fonte fica em Modelos/<nome>.forma e o modelo em Modelos/<nome>.glb. O Forma desenha a prévia de quatro vistas; o glb entra em qualquer obra.").size(10.5).color(p.faint));
        });
        if run {
            st.visual.run_model(&root);
        }
        let models: Vec<String> = self.vault.as_ref().map(|v| v.files.iter().filter(|e| !e.folder && matches!(e.path.rsplit_once('.').map(|x| x.1.to_ascii_lowercase()).as_deref(), Some("glb" | "gltf" | "obj" | "stl" | "3mf" | "step"))).map(|e| e.path.clone()).collect()).unwrap_or_default();
        ui.scope_builder(egui::UiBuilder::new().max_rect(right.shrink2(egui::vec2(4.0, 6.0))), |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("prévia").font(crate::kit::medium(12.0)).color(p.text));
                if let Some(rel) = &st.visual.model_rel {
                    if crate::kit::quiet(ui, Some(crate::icons::EXTERNAL_LINK), "abrir o .glb", p).clicked() {
                        let _ = open::that(root.join(rel));
                    }
                }
            });
            if let Some((_, tex)) = &st.visual.model_preview {
                let avail = ui.available_size();
                let sz = tex.size_vec2();
                let k = (avail.x / sz.x).min((avail.y - 120.0) / sz.y).min(1.0);
                ui.add(egui::Image::new((tex.id(), sz * k)).corner_radius(4.0));
            } else {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    ui.label(crate::kit::icon(crate::icons::SHAPES, 30.0).color(p.faint));
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("a prévia do modelo aparece aqui").size(12.0).color(p.faint));
                });
            }
            ui.add_space(10.0);
            crate::kit::section(ui, "modelos do cofre", p);
            egui::ScrollArea::vertical().id_salt("visual-models").max_height(110.0).show(ui, |ui| {
                if models.is_empty() {
                    ui.label(egui::RichText::new("nenhum .glb/.obj/.stl ainda").size(11.0).color(p.faint));
                }
                for m in &models {
                    if crate::kit::Row::new(m.rsplit('/').next().unwrap_or(m)).icon(crate::icons::SHAPES).show(ui, p).clicked() {
                        let _ = open::that(root.join(m));
                    }
                }
            });
        });
    }

    fn visual_open(&mut self, st: &mut Studio, rel: &str) {
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else { return };
        if let Err(e) = st.visual.open(&root, rel) {
            st.toast = Some(e);
        }
    }

    fn visual_new_board(&mut self, st: &mut Studio) {
        let Some(v) = &self.vault else { return };
        let rel = v.available_path("Storyboard", "storyboard");
        let root = v.root.clone();
        match st.visual.create(&root, &rel) {
            Ok(()) => {
                if let Some(v) = self.vault.as_mut() {
                    v.rescan();
                }
                st.toast = Some(format!("Storyboard criado: {rel}"));
            }
            Err(e) => st.toast = Some(e),
        }
    }

    /// The left pane: the same image library, with its mosaic and viewer.
    fn visual_images(&mut self, st: &mut Studio, ui: &mut egui::Ui) {
        let p = self.palette;
        if let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) {
            let ctx = ui.ctx().clone();
            self.images.open(&root, &ctx);
            // rescan reads the vault's setting; the studio always shows the vault
            self.images.show_vault = true;
        }
        let act = match self.vault.as_ref() {
            Some(v) => self.images.center_ui(ui, p, v),
            None => None,
        };
        match act {
            Some(crate::images_ui::ImageAction::Insert(keys)) => {
                let paths = {
                    let Some(v) = &self.vault else { return };
                    keys.iter()
                        .map(|k| if std::path::Path::new(k).is_absolute() { std::path::PathBuf::from(k) } else { v.abs(k) })
                        .collect::<Vec<_>>()
                };
                let mut sent = 0;
                if let Some(b) = st.visual.board.as_mut() {
                    b.add_reference_paths(&paths);
                    sent = paths.len();
                }
                if sent > 0 {
                    st.toast = Some(format!("{sent} {} no storyboard", if sent == 1 { "imagem posta" } else { "imagens postas" }));
                } else {
                    st.toast = Some("Abra um storyboard para receber as imagens.".into());
                }
            }
            Some(crate::images_ui::ImageAction::OpenNote(n)) => {
                st.kind = crate::studios::Kind::Home;
                self.open(&n, false);
            }
            Some(crate::images_ui::ImageAction::MoveTo(keys, folder)) => self.move_pictures(keys, &folder),
            Some(crate::images_ui::ImageAction::CollectionNote(folder)) => self.collection_note(&folder),
            Some(crate::images_ui::ImageAction::Print(key)) => {
                st.visual.tab = Tab::Print;
                st.visual.print.open(&key);
            }
            _ => {}
        }
    }

    /// The retícula tab: the print filter gallery over a library picture.
    fn visual_print(&mut self, st: &mut Studio, ui: &mut egui::Ui) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        // the gallery reads the library, so keep its scan being collected
        // even when the studio tab is not the one on screen
        self.images.poll(&ctx);
        if self.images.entries.is_empty() {
            if let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) {
                self.images.open(&root, &ctx);
            }
        }
        // opening the tab with a picture in the viewer starts from it
        if st.visual.print.source.is_none() {
            let key = self.images.viewer.as_ref().and_then(|v| self.images.entries.get(v.idx)).map(|e| e.key.clone());
            if let Some(key) = key {
                st.visual.print.open(&key);
            }
        }
        let saved = {
            let entries = &self.images.entries;
            st.visual.print.ui(ui, p, entries)
        };
        if let Some(path) = saved {
            self.images.rescan();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("imagem").to_string();
            st.toast = Some(format!("Retícula salva: {name}"));
        }
    }

    /// The right pane: the storyboard, drawn by the same editor as the tab.
    fn visual_board(&mut self, st: &mut Studio, ui: &mut egui::Ui) {
        let p = self.palette;
        if st.visual.board.is_none() {
            let boards = st.visual.boards.clone();
            let mut pick = None;
            let mut new = false;
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.16);
                ui.label(egui::RichText::new("nenhum storyboard aberto").size(16.0).color(p.text));
                ui.add_space(6.0);
                ui.label(egui::RichText::new("escolha um do cofre ou comece outro").size(12.5).color(p.faint));
                ui.add_space(18.0);
                if ui.button(egui::RichText::new("novo storyboard").size(13.0)).clicked() {
                    new = true;
                }
                if !boards.is_empty() {
                    ui.add_space(20.0);
                    for b in boards {
                        let name = b.strip_suffix(".storyboard").unwrap_or(&b).to_string();
                        if ui.link(egui::RichText::new(name).size(13.0)).clicked() {
                            pick = Some(b.clone());
                        }
                    }
                }
            });
            if new {
                self.visual_new_board(st);
            }
            if let Some(rel) = pick {
                let root = self.vault.as_ref().map(|v| v.root.clone());
                if let Some(root) = root {
                    if let Err(e) = st.visual.open(&root, &rel) {
                        st.toast = Some(e);
                    }
                }
            }
            return;
        }
        let mut msg = None;
        let mut link = None;
        if let Some(b) = st.visual.board.as_mut() {
            msg = b.ui(ui, p);
            link = b.open.take();
        }
        if let Some(m) = msg {
            st.toast = Some(m);
        }
        if let Some(rel) = link {
            let root = self.vault.as_ref().map(|v| v.root.clone());
            if let Some(root) = root {
                if let Err(e) = st.visual.open(&root, &rel) {
                    st.toast = Some(e);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real integration with the Forma CLI, skipped when it is absent.
    #[test]
    fn o_forma_gera_um_glb_quando_instalado() {
        let Some(forma) = Visual::forma() else {
            eprintln!("forma ausente: o teste de modelagem foi pulado");
            return;
        };
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("peca.forma");
        std::fs::write(&src, EXAMPLE).unwrap();
        let out = d.path().join("peca.glb");
        let png = d.path().join("peca.png");
        let o = forma_command(&forma, &src, &out, &png).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        assert!(out.is_file());
        assert!(png.is_file());
    }
}
