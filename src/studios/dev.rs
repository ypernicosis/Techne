//! Dev studio: a KiCad-inspired schematic + PCB workflow, a code workbench
//! and a DC simulator.
//!
//! Schematic → netlist → footprints on the board → tracks/vias → DRC →
//! KiCad/Gerber/SVG. The EDA model lives in `techne_core::eda`; this file is
//! the canvas and the inspector.

use crate::app::App;
use crate::studios::{header, Studio};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;
use techne_core::dev::{solve, Circuit, Part, Solution};
use techne_core::native::{Kind as NativeKind, Package};
use techne_core::eda::{from_kicad_pcb, Comp, DrcError, Footprint, Label, Layer, Pad, Pcb, Schematic, Symbol, Track, Via, Wire};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Code,
    Schematic,
    Board,
    Sim,
    Motor,
    /// The game-asset light: rim-lit sprite, normal map and GLSL.
    Game,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SchTool {
    Select,
    Place(Symbol),
    Wire,
    Rotate,
    Delete,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PcbTool {
    Select,
    Route,
    Via,
    Delete,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Cfg {
    #[serde(default)]
    folder: String,
    #[serde(default)]
    command: String,
    #[serde(default)]
    schematic: String,
    #[serde(default)]
    pcb: String,
}

/// The dev studio's own engine viewport: a worker owns the simulation and the
/// renderer, the UI only uploads the last frame as a texture.
pub struct Motor {
    pub tx: Option<mpsc::Sender<MotorCmd>>,
    pub rx: Option<Receiver<MotorMsg>>,
    pub tex: Option<egui::TextureHandle>,
    pub scene: usize,
    pub playing: bool,
    pub status: String,
    pub model: Option<PathBuf>,
    pub size: (usize, usize),
}

pub enum MotorCmd {
    Scene(usize),
    Play(bool),
    Shot,
    Export(PathBuf),
}

pub enum MotorMsg {
    Frame(usize, usize, Vec<u8>),
    Status(String),
}

impl Default for Motor {
    fn default() -> Self {
        Motor { tx: None, rx: None, tex: None, scene: 0, playing: true, status: String::new(), model: None, size: (480, 270) }
    }
}

pub struct Dev {
    pub tab: Tab,
    pub motor: Motor,
    pub light: crate::studios::light::LightTool,
    pub folder: Option<PathBuf>,
    files: Vec<String>,
    pub open: Option<String>,
    pub text: String,
    saved: String,
    pub dirty: bool,
    pub output: String,
    running: Option<Receiver<String>>,
    pub command: String,
    pub schematic: Schematic,
    pub pcb: Pcb,
    pub sch_tool: SchTool,
    pub sel_comp: Option<usize>,
    pub wire_start: Option<(f32, f32)>,
    pub sch_zoom: f32,
    pub pcb_tool: PcbTool,
    pub sel_fp: Option<usize>,
    pub route_start: Option<(f32, f32)>,
    pub route_net: String,
    pub pcb_layer: Layer,
    pub drc: Vec<DrcError>,
    pub show_ratsnest: bool,
    pub show_refs: bool,
    pub show_grid: bool,
    pub show_top: bool,
    pub show_bottom: bool,
    pub label_text: String,
    pub pcb_rel: Option<String>,
    pub status: Option<String>,
    pub new_file: String,
    pub circuit: Circuit,
    pub solution: Option<Solution>,
    pub circuit_error: Option<String>,
    drag_comp: Option<(usize, egui::Pos2, f32, f32)>,
    drag_fp: Option<(usize, egui::Pos2, f32, f32)>,
    pcb_zoom: f32,
}

impl Default for Dev {
    fn default() -> Self {
        let mut circuit = Circuit { nodes: 3, parts: Vec::new() };
        circuit.parts.push(Part::Fonte { a: 1, b: 0, volts: 5.0 });
        circuit.parts.push(Part::Resistor { a: 1, b: 2, ohms: 1000.0 });
        circuit.parts.push(Part::Resistor { a: 2, b: 0, ohms: 1000.0 });
        let schematic = Schematic::add_demo();
        let mut pcb = Pcb::new("placa", 100.0, 80.0);
        pcb.update_from_schematic(&schematic);
        Dev {
            tab: Tab::Schematic,
            motor: Motor::default(),
            light: crate::studios::light::LightTool::default(),
            folder: None,
            files: Vec::new(),
            open: None,
            text: String::new(),
            saved: String::new(),
            dirty: false,
            output: String::new(),
            running: None,
            command: "cargo run".into(),
            schematic,
            pcb,
            sch_tool: SchTool::Select,
            sel_comp: None,
            wire_start: None,
            sch_zoom: 1.0,
            pcb_tool: PcbTool::Select,
            sel_fp: None,
            route_start: None,
            route_net: String::new(),
            pcb_layer: Layer::Top,
            drc: Vec::new(),
            show_ratsnest: true,
            show_refs: true,
            show_grid: true,
            show_top: true,
            show_bottom: true,
            label_text: String::new(),
            pcb_rel: None,
            status: None,
            new_file: String::new(),
            circuit,
            solution: None,
            circuit_error: None,
            drag_comp: None,
            drag_fp: None,
            pcb_zoom: 1.0,
        }
    }
}

fn cfg_path(root: &Path) -> PathBuf {
    root.join(".obsidian/techne/dev.json")
}

impl Dev {
    pub fn refresh(&mut self, root: &Path) {
        let cfg: Cfg = std::fs::read_to_string(cfg_path(root)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if !cfg.folder.is_empty() {
            let f = PathBuf::from(&cfg.folder);
            if f.is_dir() {
                self.folder = Some(f);
                self.list_files();
            }
        }
        if !cfg.command.is_empty() {
            self.command = cfg.command;
        }
        if let Ok(text) = std::fs::read_to_string(root.join(if cfg.schematic.is_empty() { "Dev/esquema.json" } else { &cfg.schematic })) {
            if let Ok(s) = serde_json::from_str::<Schematic>(&text) { self.schematic = s; }
        }
        if let Ok(text) = std::fs::read_to_string(root.join(if cfg.pcb.is_empty() { "Dev/placa.json" } else { &cfg.pcb })) {
            if let Ok(p) = serde_json::from_str::<Pcb>(&text) {
                self.pcb = p;
                self.pcb_rel = Some(if cfg.pcb.is_empty() { "Dev/placa.json".into() } else { cfg.pcb.clone() });
            }
        } else if self.pcb.footprints.is_empty() {
            self.pcb.update_from_schematic(&self.schematic);
        }
        if let Ok(text) = std::fs::read_to_string(root.join("Dev/circuito.json")) {
            if let Ok(c) = serde_json::from_str::<Circuit>(&text) { self.circuit = c; }
        }
        if self.solution.is_none() {
            self.solution = solve(&self.circuit).ok();
        }
        if let Ok(t) = std::env::var("TECHNE_DEV_TAB") {
            self.tab = match t.as_str() {
                "placa" | "board" => Tab::Board,
                "projeto" | "code" => Tab::Code,
                "sim" | "simulacao" => Tab::Sim,
                "motor" | "engine" => Tab::Motor,
                "jogo" | "game" | "luz" | "light" => Tab::Game,
                _ => Tab::Schematic,
            };
        } else if self.folder.is_none() {
            self.tab = Tab::Schematic;
        }
    }

    pub fn save(&mut self, root: &Path) {
        let cfg = Cfg {
            folder: self.folder.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
            command: self.command.clone(),
            schematic: "Dev/esquema.json".into(),
            pcb: self.pcb_rel.clone().unwrap_or_else(|| "Dev/placa.json".into()),
        };
        if let Some(dir) = cfg_path(root).parent() { let _ = std::fs::create_dir_all(dir); }
        let _ = std::fs::write(cfg_path(root), serde_json::to_string_pretty(&cfg).unwrap_or_default());
        let _ = std::fs::create_dir_all(root.join("Dev"));
        let _ = std::fs::write(root.join("Dev/esquema.json"), serde_json::to_string_pretty(&self.schematic).unwrap_or_default());
        let _ = std::fs::write(root.join("Dev/circuito.json"), serde_json::to_string_pretty(&self.circuit).unwrap_or_default());
        if let Some(rel) = &self.pcb_rel {
            let _ = self.pcb.save(root, rel);
        } else {
            let rel = "Dev/placa.json";
            if self.pcb.save(root, rel).is_ok() { self.pcb_rel = Some(rel.into()); }
        }
    }

    fn list_files(&mut self) {
        self.files.clear();
        let Some(folder) = &self.folder else { return };
        let mut out = Vec::new();
        walk(folder, folder, 0, &mut out);
        out.sort_by_key(|p| p.to_lowercase());
        self.files = out;
    }

    fn open_file(&mut self, rel: &str) {
        let Some(folder) = &self.folder else { return };
        match std::fs::read_to_string(folder.join(rel)) {
            Ok(text) => { self.open = Some(rel.into()); self.saved = text.clone(); self.text = text; self.dirty = false; }
            Err(e) => self.status = Some(format!("Não consegui abrir {rel}: {e}")),
        }
    }

    fn save_file(&mut self) {
        let (Some(folder), Some(rel)) = (&self.folder, &self.open) else { return };
        match std::fs::write(folder.join(rel), &self.text) {
            Ok(()) => { self.saved = self.text.clone(); self.dirty = false; self.status = Some(format!("{rel} salvo.")); }
            Err(e) => self.status = Some(format!("Não consegui salvar: {e}")),
        }
    }

    fn new_file(&mut self) {
        let name = self.new_file.trim().to_string();
        let Some(folder) = &self.folder else { return };
        if name.is_empty() || name.contains("..") { return; }
        let path = folder.join(&name);
        if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
        if !path.exists() { if let Err(e) = std::fs::write(&path, "") { self.status = Some(format!("{e}")); return; } }
        self.list_files();
        self.open_file(&name);
        self.new_file.clear();
    }

    fn run(&mut self) {
        let Some(folder) = &self.folder else { self.status = Some("Abra uma pasta de projeto primeiro.".into()); return };
        let cmd = self.command.clone();
        if cmd.trim().is_empty() { return; }
        let (tx, rx) = mpsc::channel();
        let dir = folder.clone();
        self.output.push_str(&format!("\n$ {cmd}\n"));
        std::thread::spawn(move || {
            let mut c = if cfg!(windows) { std::process::Command::new("cmd") } else { std::process::Command::new("sh") };
            if cfg!(windows) { c.args(["/C", &cmd]); } else { c.args(["-c", &cmd]); }
            c.current_dir(dir).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
            match c.spawn() {
                Ok(mut child) => {
                    use std::io::Read as _;
                    if let Some(out) = child.stdout.take() {
                        let tx = tx.clone(); let mut out = out; let mut buf = [0u8; 4096];
                        while let Ok(n) = out.read(&mut buf) { if n == 0 { break; } let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned()); }
                    }
                    if let Some(mut err) = child.stderr.take() {
                        let tx = tx.clone(); let mut buf = [0u8; 4096];
                        while let Ok(n) = err.read(&mut buf) { if n == 0 { break; } let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned()); }
                    }
                    let code = child.wait().ok().and_then(|s| s.code());
                    let _ = tx.send(format!("\n— fim ({}) —\n", code.map(|c| c.to_string()).unwrap_or_else(|| "?".into())));
                }
                Err(e) => { let _ = tx.send(format!("não consegui executar: {e}\n")); }
            }
        });
        self.running = Some(rx);
    }

    fn poll_run(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.running else { return };
        let mut done = false;
        loop {
            match rx.try_recv() {
                Ok(s) => self.output.push_str(&s),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => { done = true; break; }
            }
        }
        if done { self.running = None; } else { ctx.request_repaint_after(Duration::from_millis(150)); }
    }

    fn update_pcb(&mut self) {
        self.pcb.update_from_schematic(&self.schematic);
        self.status = Some(format!("Placa atualizada: {} pegadas, {} pads.", self.pcb.footprints.len(), self.pcb.pad_worlds().len()));
    }

    fn drc(&mut self) {
        self.drc = self.pcb.drc();
        let errors = self.drc.iter().filter(|e| e.error).count();
        self.status = Some(format!("DRC: {} erros, {} avisos.", errors, self.drc.len() - errors));
    }

    fn export_board(&mut self, root: &Path, kind: &str) {
        let stem = self.pcb_rel.clone().unwrap_or_else(|| "Dev/placa.json".into());
        let stem = stem.trim_end_matches(".json");
        let (path, text) = match kind {
            "kicad" => (format!("{stem}.kicad_pcb"), self.pcb.to_kicad_pcb()),
            "svg" => (format!("{stem}.svg"), self.pcb.to_svg()),
            "gbr-top" => (format!("{stem}-F_Cu.gbr"), self.pcb.to_gerber(Layer::Top)),
            _ => (format!("{stem}-B_Cu.gbr"), self.pcb.to_gerber(Layer::Bottom)),
        };
        let abs = root.join(&path);
        if let Some(d) = abs.parent() { let _ = std::fs::create_dir_all(d); }
        match std::fs::write(&abs, text) {
            Ok(()) => self.status = Some(format!("Exportado: {path}")),
            Err(e) => self.status = Some(format!("Não consegui exportar: {e}")),
        }
    }
}

fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
    if depth > 5 || out.len() > 2000 { return; }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || matches!(name.as_str(), "target" | "node_modules" | "dist" | "build" | ".git") { continue; }
        let path = e.path();
        if path.is_dir() { walk(root, &path, depth + 1, out); }
        else if let Ok(rel) = path.strip_prefix(root) { out.push(rel.to_string_lossy().replace('\\', "/")); }
    }
}

fn snap(v: f32, step: f32) -> f32 { (v / step).round() * step }

fn sch_scale(rect: egui::Rect, zoom: f32) -> f32 {
    (rect.width() / 120.0).min(rect.height() / 80.0) * 0.9 * zoom
}

fn sch_origin(rect: egui::Rect, scale: f32) -> egui::Pos2 {
    rect.center() - egui::vec2(60.0 * scale, 40.0 * scale)
}

fn sch_to_screen(x: f32, y: f32, rect: egui::Rect, zoom: f32) -> egui::Pos2 {
    let s = sch_scale(rect, zoom);
    sch_origin(rect, s) + egui::vec2(x * s, y * s)
}

fn sch_to_mm(p: egui::Pos2, rect: egui::Rect, zoom: f32) -> (f32, f32) {
    let s = sch_scale(rect, zoom);
    let o = sch_origin(rect, s);
    ((p.x - o.x) / s, (p.y - o.y) / s)
}

fn rot_pt(x: f32, y: f32, deg: i32) -> (f32, f32) {
    match ((deg % 360) + 360) % 360 {
        90 => (-y, x),
        180 => (-x, -y),
        270 => (y, -x),
        _ => (x, y),
    }
}

/// The KiCad-ish glyph of a component: thin strokes, pin dots, no fills.
fn draw_symbol(painter: &egui::Painter, comp: &Comp, rect: egui::Rect, zoom: f32, color: egui::Color32) {
    let s = sch_scale(rect, zoom);
    let c = sch_to_screen(comp.x, comp.y, rect, zoom);
    let xf = |x: f32, y: f32| {
        let (rx, ry) = rot_pt(x, y, comp.rotation);
        c + egui::vec2(rx * s, ry * s)
    };
    let stroke = egui::Stroke::new(1.3_f32, color);
    let thin = egui::Stroke::new(1.0_f32, color);
    let line = |pts: &[(f32, f32)]| {
        let v: Vec<egui::Pos2> = pts.iter().map(|(x, y)| xf(*x, *y)).collect();
        painter.add(egui::Shape::line(v, stroke));
    };
    match comp.symbol {
        Symbol::Resistor => line(&[(-5.0, 0.0), (-3.4, 0.0), (-2.8, -2.0), (-1.4, 2.0), (0.0, -2.0), (1.4, 2.0), (2.8, -2.0), (3.4, 0.0), (5.0, 0.0)]),
        Symbol::Capacitor => {
            line(&[(-5.0, 0.0), (-1.4, 0.0)]);
            line(&[(1.4, 0.0), (5.0, 0.0)]);
            line(&[(-1.4, -3.2), (-1.4, 3.2)]);
            line(&[(1.4, -3.2), (1.4, 3.2)]);
        }
        Symbol::Inductor => line(&[(-5.0, 0.0), (-3.2, 0.0), (-2.4, -2.2), (-1.2, 0.0), (0.0, -2.2), (1.2, 0.0), (2.4, -2.2), (3.2, 0.0), (5.0, 0.0)]),
        Symbol::Diode | Symbol::Led => {
            line(&[(-5.0, 0.0), (-2.2, 0.0)]);
            line(&[(2.2, 0.0), (5.0, 0.0)]);
            line(&[(-2.2, -3.0), (2.2, 0.0), (-2.2, 3.0), (-2.2, -3.0)]);
            line(&[(2.2, -3.0), (2.2, 3.0)]);
            if comp.symbol == Symbol::Led {
                line(&[(1.0, -2.6), (3.8, -5.2)]);
                line(&[(3.8, -5.2), (2.9, -5.0)]);
                line(&[(3.8, -5.2), (3.6, -4.3)]);
                line(&[(2.2, -1.4), (5.0, -4.0)]);
                line(&[(5.0, -4.0), (4.1, -3.8)]);
                line(&[(5.0, -4.0), (4.8, -3.1)]);
            }
        }
        Symbol::Source => {
            line(&[(0.0, -6.0), (0.0, -4.0)]);
            line(&[(0.0, 4.0), (0.0, 6.0)]);
            painter.circle_stroke(c, 4.0 * s, stroke);
            line(&[(-1.6, -1.5), (1.6, -1.5)]);
            line(&[(-1.6, 1.5), (1.6, 1.5)]);
            line(&[(0.0, -3.1), (0.0, 0.1)]);
        }
        Symbol::Ground => {
            line(&[(0.0, -5.0), (0.0, 0.0)]);
            line(&[(-3.2, 0.0), (3.2, 0.0)]);
            line(&[(-2.1, 1.6), (2.1, 1.6)]);
            line(&[(-1.0, 3.2), (1.0, 3.2)]);
        }
        Symbol::Ic => {
            let r = egui::Rect::from_two_pos(xf(-10.0, -5.0), xf(10.0, 5.0));
            painter.rect_stroke(r, 1.0, stroke, egui::StrokeKind::Inside);
            for (x, y) in [(-13.0, -5.0), (-13.0, 5.0), (13.0, -5.0), (13.0, 5.0)] {
                let a = xf(if x < 0.0 { -10.0 } else { 10.0 }, y);
                let b = xf(x, y);
                painter.line_segment([a, b], thin);
            }
        }
    }
    for (_, px, py) in comp.pins() {
        painter.circle_filled(sch_to_screen(px, py, rect, zoom), (1.7 * s * 0.25).clamp(1.4, 3.0), color);
    }
}

fn pcb_scale(rect: egui::Rect, pcb: &Pcb, zoom: f32) -> f32 {
    (rect.width() / pcb.width.max(1.0)).min(rect.height() / pcb.height.max(1.0)) * 0.9 * zoom
}

fn pcb_origin(rect: egui::Rect, pcb: &Pcb, scale: f32) -> egui::Pos2 {
    rect.center() - egui::vec2(pcb.width * scale / 2.0, pcb.height * scale / 2.0)
}

fn pcb_to_screen(x: f32, y: f32, rect: egui::Rect, pcb: &Pcb, zoom: f32) -> egui::Pos2 {
    let s = pcb_scale(rect, pcb, zoom);
    pcb_origin(rect, pcb, s) + egui::vec2(x * s, y * s)
}

fn pcb_to_mm(p: egui::Pos2, rect: egui::Rect, pcb: &Pcb, zoom: f32) -> (f32, f32) {
    let s = pcb_scale(rect, pcb, zoom);
    let o = pcb_origin(rect, pcb, s);
    ((p.x - o.x) / s, (p.y - o.y) / s)
}

impl App {
    pub(crate) fn dev_ui(&mut self, st: &mut Studio, ui: &mut egui::Ui) -> bool {
        let p = self.palette;
        let act = header(self, st, ui, "dev studio", "esquema, placa, código e simulação");
        if act.back {
            if let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) { st.dev.save(&root); }
            st.kind = crate::studios::Kind::Home;
            return true;
        }
        if act.notes {
            if let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) { st.dev.save(&root); }
            return false;
        }
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else { return true };
        st.dev.poll_run(ui.ctx());
        ui.add_space(6.0);
        let tabs = [(crate::icons::CODE, "projeto", Tab::Code), (crate::icons::ZAP, "esquema", Tab::Schematic), (crate::icons::COMPONENT, "placa", Tab::Board), (crate::icons::SIGMA, "simulação", Tab::Sim), (crate::icons::GRID_2X2, "motor", Tab::Motor), (crate::icons::SUN, "jogo", Tab::Game)];
        let sel = tabs.iter().position(|t| t.2 == st.dev.tab).unwrap_or(0);
        let items: Vec<(&str, &str)> = tabs.iter().map(|t| (t.0, t.1)).collect();
        ui.horizontal(|ui| {
            if let Some(i) = crate::kit::tabs(ui, &items, sel, p) {
                st.dev.tab = tabs[i].2;
            }
            if let Some(s) = &st.dev.status {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(s).size(11.0).color(p.faint));
                });
            }
        });
        crate::kit::hairline(ui, p);
        ui.add_space(4.0);
        match st.dev.tab {
            Tab::Code => self.dev_code(st, ui),
            Tab::Schematic => self.dev_schematic(st, ui, &root),
            Tab::Board => self.dev_board(st, ui, &root),
            Tab::Sim => self.dev_sim(st, ui),
            Tab::Motor => self.dev_motor(st, ui),
            Tab::Game => self.dev_game(st, ui, &root),
        }
        true
    }

    fn dev_code(&mut self, st: &mut Studio, ui: &mut egui::Ui) {
        let p = self.palette;
        let full = ui.available_rect_before_wrap();
        let left = egui::Rect::from_min_max(full.min, egui::pos2(full.min.x + 250.0, full.max.y));
        let right = egui::Rect::from_min_max(egui::pos2(left.max.x + 8.0, full.min.y), full.max);
        ui.painter().vline(left.max.x + 4.0, full.y_range(), egui::Stroke::new(1.0_f32, p.border));
        let mut open = None;
        let mut pick_folder = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(left.shrink2(egui::vec2(4.0, 6.0))), |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("projeto").font(crate::kit::medium(12.0)).color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::kit::icon_button(ui, crate::icons::FOLDER_OPEN, "abrir pasta", false, p).clicked() { pick_folder = true; }
                });
            });
            if let Some(f) = &st.dev.folder { ui.label(egui::RichText::new(f.to_string_lossy()).size(10.5).color(p.faint)); }
            else { ui.label(egui::RichText::new("nenhuma pasta aberta").size(11.5).color(p.faint)); }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut st.dev.new_file).hint_text("novo arquivo").desired_width(130.0));
                if crate::kit::quiet(ui, Some(crate::icons::FILE_PLUS), "criar", p).clicked() { st.dev.new_file(); }
            });
            egui::ScrollArea::vertical().id_salt("dev-files").auto_shrink([false, false]).show(ui, |ui| {
                for f in &st.dev.files {
                    let sel = st.dev.open.as_deref() == Some(f.as_str());
                    if crate::kit::Row::new(f).icon(crate::icons::FILE_TEXT).selected(sel).show(ui, p).clicked() { open = Some(f.clone()); }
                }
            });
        });
        if pick_folder {
            if let Some(dir) = rfd::FileDialog::new().set_title("Abrir pasta do projeto").pick_folder() {
                st.dev.folder = Some(dir);
                st.dev.open = None;
                st.dev.list_files();
                st.dev.save(&self.vault.as_ref().map(|v| v.root.clone()).unwrap_or_default());
            }
        }
        if let Some(rel) = open { st.dev.open_file(&rel); }
        ui.scope_builder(egui::UiBuilder::new().max_rect(right.shrink2(egui::vec2(4.0, 6.0))), |ui| {
            if st.dev.open.is_none() {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.2);
                    ui.label(crate::kit::icon(crate::icons::CODE, 34.0).color(p.faint));
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new(if st.dev.folder.is_some() { "Escolha um arquivo à esquerda" } else { "Abra uma pasta e escolha um arquivo" }).font(crate::kit::medium(17.0)).color(p.text));
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("O editor é de texto puro. O botão executar roda o comando no terminal do projeto.").size(12.5).color(p.muted));
                });
                return;
            }
            let name = st.dev.open.clone().unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&name).font(crate::kit::medium(13.0)).color(p.text));
                if st.dev.dirty { ui.label(egui::RichText::new("· não salvo").size(11.0).color(p.accent_strong)); }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::kit::quiet(ui, Some(crate::icons::SAVE), "salvar", p).clicked() { st.dev.save_file(); }
                    if crate::kit::quiet(ui, Some(crate::icons::PLAY), "executar", p).clicked() { st.dev.run(); }
                    ui.add(egui::TextEdit::singleline(&mut st.dev.command).desired_width(160.0).font(egui::TextStyle::Monospace));
                });
            });
            let out_h = if st.dev.output.is_empty() { 0.0 } else { 130.0 };
            let editor_h = (ui.available_height() - out_h - 6.0).max(80.0);
            egui::ScrollArea::both().id_salt("dev-editor").auto_shrink([false, false]).max_height(editor_h).show(ui, |ui| {
                let r = ui.add(egui::TextEdit::multiline(&mut st.dev.text).font(egui::TextStyle::Monospace).code_editor().desired_width(f32::INFINITY).desired_rows(30));
                if r.changed() { st.dev.dirty = st.dev.text != st.dev.saved; }
            });
            if !st.dev.output.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("saída").font(crate::kit::medium(11.0)).color(p.text));
                    if crate::kit::quiet(ui, Some(crate::icons::TRASH_2), "limpar", p).clicked() { st.dev.output.clear(); }
                });
                egui::ScrollArea::vertical().id_salt("dev-out").stick_to_bottom(true).max_height(110.0).show(ui, |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&st.dev.output).monospace().size(11.0)).wrap());
                });
            }
        });
    }

    fn dev_schematic(&mut self, st: &mut Studio, ui: &mut egui::Ui, root: &Path) {
        let p = self.palette;
        let mut save_tsch = false;
        let mut open_tsch = false;
        let mut export: Option<&str> = None;
        let mut update = false;
        ui.horizontal(|ui| {
            ui.add_space(2.0);
            crate::studios::chrome::menu(ui, "arquivo", p, |ui| {
                if crate::kit::menu_item(ui, crate::icons::SAVE, "salvar .tsch", p) { save_tsch = true; ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::FOLDER_OPEN, "abrir .tsch", p) { open_tsch = true; ui.close(); }
                crate::kit::menu_sep(ui, p);
                if crate::kit::menu_item(ui, crate::icons::TABLE, "netlist CSV (Altium/Proteus)", p) { export = Some("csv"); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::SIGMA, "netlist SPICE", p) { export = Some("spice"); ui.close(); }
            });
            crate::studios::chrome::menu(ui, "esquema", p, |ui| {
                if crate::kit::menu_item(ui, crate::icons::REFRESH_CW, "atualizar placa a partir do esquema", p) { update = true; ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::TRASH_2, "limpar fios", p) { st.dev.schematic.wires.clear(); ui.close(); }
            });
            crate::studios::chrome::menu(ui, "ver", p, |ui| {
                if crate::kit::menu_item(ui, crate::icons::MAXIMIZE, "zoom 100%", p) { st.dev.sch_zoom = 1.0; ui.close(); }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                if crate::kit::primary(ui, "atualizar placa", p).clicked() { update = true; }
                ui.label(egui::RichText::new(format!("{} comp · {} redes · {} fios", st.dev.schematic.comps.len(), st.dev.schematic.netlist().nets.len(), st.dev.schematic.wires.len())).monospace().size(9.5).color(p.faint));
            });
        });
        crate::kit::hairline(ui, p);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(2.0);
            for (sym, label) in [(Symbol::Resistor, "R"), (Symbol::Capacitor, "C"), (Symbol::Inductor, "L"), (Symbol::Diode, "D"), (Symbol::Led, "LED"), (Symbol::Source, "V"), (Symbol::Ground, "GND"), (Symbol::Ic, "IC")] {
                let on = st.dev.sch_tool == SchTool::Place(sym);
                if crate::kit::chip(ui, Some(crate::icons::COMPONENT), label, on, p).clicked() {
                    st.dev.sch_tool = if on { SchTool::Select } else { SchTool::Place(sym) };
                }
            }
            ui.separator();
            ui.label(egui::RichText::new("rótulo").size(10.0).color(p.faint));
            ui.add(egui::TextEdit::singleline(&mut st.dev.label_text).hint_text("GND").desired_width(64.0));
            if crate::kit::quiet(ui, Some(crate::icons::PLUS), "colocar", p).clicked() {
                let text = st.dev.label_text.trim().to_string();
                if !text.is_empty() {
                    st.dev.schematic.labels.push(Label { text: text.clone(), x: 50.0, y: 50.0 });
                    st.dev.label_text.clear();
                    st.dev.status = Some(format!("Rótulo {text} posto no centro; arraste-o se quiser."));
                }
            }
        });
        crate::kit::hairline(ui, p);
        if save_tsch {
            let content = serde_json::to_value(&st.dev.schematic).unwrap_or_default();
            let mut pkg = Package::new(NativeKind::Schematic, "esquema", content);
            pkg = pkg.with_source("Dev/esquema.tsch");
            match pkg.save(&root.join("Dev/esquema.tsch")) {
                Ok(()) => st.dev.status = Some("Salvo em Dev/esquema.tsch".into()),
                Err(e) => st.dev.status = Some(e),
            }
        }
        if open_tsch {
            if let Some(f) = rfd::FileDialog::new().add_filter("Techne esquema", &["tsch"]).pick_file() {
                match Package::load(&f).and_then(|p| serde_json::from_value::<Schematic>(p.content).map_err(|e| e.to_string())) {
                    Ok(s) => { st.dev.schematic = s; st.dev.sel_comp = None; st.dev.status = Some(format!("Aberto: {}", f.display())); }
                    Err(e) => st.dev.status = Some(e),
                }
            }
        }
        if let Some(k) = export {
            let (rel, text) = if k == "csv" { ("Dev/netlist.csv", st.dev.schematic.to_csv()) } else { ("Dev/esquema.cir", st.dev.schematic.to_spice()) };
            match std::fs::write(root.join(rel), text) { Ok(()) => st.dev.status = Some(format!("Salvo em {rel}")), Err(e) => st.dev.status = Some(e.to_string()) }
        }
        if update { st.dev.update_pcb(); st.dev.save(root); st.dev.status = Some("Placa atualizada a partir do esquema.".into()); }

        let full = ui.available_rect_before_wrap();
        let status_h = 20.0;
        let body = egui::Rect::from_min_max(full.min, egui::pos2(full.max.x, (full.max.y - status_h).max(full.min.y + 120.0)));
        let rail_w = 34.0;
        let side_w = 236.0;
        let rail = egui::Rect::from_min_max(body.min, egui::pos2(body.min.x + rail_w, body.max.y));
        let side = egui::Rect::from_min_max(egui::pos2(body.max.x - side_w, body.min.y), body.max);
        let canvas = egui::Rect::from_min_max(egui::pos2(rail.max.x + 4.0, body.min.y), egui::pos2(side.min.x - 6.0, body.max.y));
        ui.painter().vline(rail.max.x + 2.0, body.y_range(), egui::Stroke::new(1.0_f32, p.border));
        ui.painter().vline(side.min.x - 3.0, body.y_range(), egui::Stroke::new(1.0_f32, p.border));
        let active = match st.dev.sch_tool { SchTool::Select => 0, SchTool::Wire => 1, SchTool::Rotate => 2, SchTool::Delete => 3, SchTool::Place(_) => 0 };
        let mut rail_click = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(rail), |ui| {
            rail_click = crate::studios::chrome::tool_rail(ui, &[
                (crate::icons::MOUSE_POINTER_2, "selecionar"),
                (crate::icons::SPLINE, "fio"),
                (crate::icons::ROTATE_CW, "girar"),
                (crate::icons::TRASH_2, "apagar"),
            ], Some(active), p);
        });
        if let Some(i) = rail_click {
            st.dev.sch_tool = match i { 1 => SchTool::Wire, 2 => SchTool::Rotate, 3 => SchTool::Delete, _ => SchTool::Select };
        }

        ui.painter().rect_filled(canvas, 4.0, p.code_bg);
        if st.dev.show_grid {
            let s = sch_scale(canvas, st.dev.sch_zoom);
            let grid = egui::Color32::from_rgba_unmultiplied(p.faint.r(), p.faint.g(), p.faint.b(), 46);
            let o = sch_origin(canvas, s);
            let mut x = 0.0;
            while x <= 120.0 {
                let gx = o.x + x * s;
                ui.painter().vline(gx, canvas.y_range(), egui::Stroke::new(0.6_f32, grid));
                x += 2.5;
            }
            let mut y = 0.0;
            while y <= 80.0 {
                let gy = o.y + y * s;
                ui.painter().hline(canvas.x_range(), gy, egui::Stroke::new(0.6_f32, grid));
                y += 2.5;
            }
        }
        for w in &st.dev.schematic.wires {
            let a = sch_to_screen(w.a.0, w.a.1, canvas, st.dev.sch_zoom);
            let b = sch_to_screen(w.b.0, w.b.1, canvas, st.dev.sch_zoom);
            ui.painter().line_segment([a, b], egui::Stroke::new(1.4_f32, egui::Color32::from_rgb(0x7f, 0xa8, 0x92)));
        }
        for (i, c) in st.dev.schematic.comps.iter().enumerate() {
            let sel = st.dev.sel_comp == Some(i);
            draw_symbol(ui.painter(), c, canvas, st.dev.sch_zoom, if sel { p.accent_strong } else { p.text });
            let center = sch_to_screen(c.x, c.y, canvas, st.dev.sch_zoom);
            let off = 5.0 * sch_scale(canvas, st.dev.sch_zoom) + 4.0;
            let color = if sel { p.accent_strong } else { p.muted };
            match c.symbol {
                Symbol::Ground => {
                    ui.painter().text(center + egui::vec2(0.0, off), egui::Align2::CENTER_TOP, &c.reference, egui::FontId::proportional(9.0), color);
                }
                _ => {
                    ui.painter().text(center - egui::vec2(0.0, off), egui::Align2::CENTER_BOTTOM, &c.reference, egui::FontId::proportional(9.0), color);
                    if !c.value.is_empty() {
                        ui.painter().text(center + egui::vec2(0.0, off), egui::Align2::CENTER_TOP, &c.value, egui::FontId::proportional(9.0), color);
                    }
                }
            }
        }
        for l in &st.dev.schematic.labels {
            let pos = sch_to_screen(l.x, l.y, canvas, st.dev.sch_zoom);
            ui.painter().text(pos + egui::vec2(7.0, -7.0), egui::Align2::LEFT_BOTTOM, &l.text, egui::FontId::monospace(9.0), p.accent);
        }
        if let Some(a) = st.dev.wire_start {
            let pa = sch_to_screen(a.0, a.1, canvas, st.dev.sch_zoom);
            if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                ui.painter().line_segment([pa, pos], egui::Stroke::new(1.0_f32, p.accent_strong));
            }
        }

        let resp = ui.interact(canvas, egui::Id::new("dev-schematic"), egui::Sense::click_and_drag());
        let mut cursor_mm = None;
        if let Some(pos) = resp.interact_pointer_pos() {
            let (mx, my) = sch_to_mm(pos, canvas, st.dev.sch_zoom);
            let (sx, sy) = (snap(mx, 2.5), snap(my, 2.5));
            cursor_mm = Some((sx, sy));
            match st.dev.sch_tool {
                SchTool::Select => {
                    if resp.clicked() {
                        let mut best = None;
                        for (i, c) in st.dev.schematic.comps.iter().enumerate() {
                            let d = ((c.x - mx).powi(2) + (c.y - my).powi(2)).sqrt();
                            if d < 9.0 && best.is_none_or(|(bd, _): (f32, usize)| d < bd) { best = Some((d, i)); }
                        }
                        st.dev.sel_comp = best.map(|(_, i)| i);
                    }
                    if resp.drag_started() {
                        let mut best: Option<(f32, usize)> = None;
                        for (i, c) in st.dev.schematic.comps.iter().enumerate() {
                            let d = ((c.x - mx).powi(2) + (c.y - my).powi(2)).sqrt();
                            if d < 9.0 && best.is_none_or(|(bd, _)| d < bd) { best = Some((d, i)); }
                        }
                        if let Some((_, i)) = best { st.dev.sel_comp = Some(i); }
                        if let Some(i) = st.dev.sel_comp {
                            let (ox, oy) = (st.dev.schematic.comps[i].x, st.dev.schematic.comps[i].y);
                            st.dev.drag_comp = Some((i, pos, ox, oy));
                        }
                    }
                    if resp.dragged() {
                        if let Some((i, start, ox, oy)) = &st.dev.drag_comp {
                            let d = pos - *start;
                            let s = sch_scale(canvas, st.dev.sch_zoom);
                            if let Some(c) = st.dev.schematic.comps.get_mut(*i) {
                                c.x = snap(*ox + d.x / s, 1.25);
                                c.y = snap(*oy + d.y / s, 1.25);
                            }
                        }
                    }
                    if resp.drag_stopped() { st.dev.drag_comp = None; }
                }
                SchTool::Place(symbol) => {
                    if resp.clicked() {
                        let i = st.dev.schematic.add(symbol, sx, sy);
                        st.dev.sel_comp = Some(i);
                    }
                }
                SchTool::Wire => {
                    if resp.clicked() {
                        match st.dev.wire_start {
                            None => st.dev.wire_start = Some((sx, sy)),
                            Some(a) => {
                                st.dev.schematic.wires.push(Wire { a, b: (sx, sy) });
                                st.dev.wire_start = Some((sx, sy));
                            }
                        }
                    }
                    if resp.secondary_clicked() { st.dev.wire_start = None; }
                }
                SchTool::Rotate => {
                    if resp.clicked() {
                        let mut best: Option<(f32, usize)> = None;
                        for (i, c) in st.dev.schematic.comps.iter().enumerate() {
                            let d = ((c.x - mx).powi(2) + (c.y - my).powi(2)).sqrt();
                            if d < 9.0 && best.is_none_or(|(bd, _)| d < bd) { best = Some((d, i)); }
                        }
                        let target = best.map(|(_, i)| i).or(st.dev.sel_comp);
                        if let Some(i) = target {
                            st.dev.sel_comp = Some(i);
                            if let Some(c) = st.dev.schematic.comps.get_mut(i) { c.rotation = (c.rotation + 90) % 360; }
                        }
                    }
                }
                SchTool::Delete => {
                    if resp.clicked() {
                        let mut best: Option<(f32, usize)> = None;
                        for (i, c) in st.dev.schematic.comps.iter().enumerate() {
                            let d = ((c.x - mx).powi(2) + (c.y - my).powi(2)).sqrt();
                            if d < 9.0 && best.is_none_or(|(bd, _)| d < bd) { best = Some((d, i)); }
                        }
                        if let Some((_, i)) = best { st.dev.schematic.comps.remove(i); st.dev.sel_comp = None; }
                        else {
                            let mut wi = None;
                            for (i, w) in st.dev.schematic.wires.iter().enumerate() {
                                if dist_seg((mx, my), w.a, w.b) < 1.5 { wi = Some(i); break; }
                            }
                            if let Some(i) = wi { st.dev.schematic.wires.remove(i); }
                        }
                    }
                }
            }
        }
        let hint = match st.dev.sch_tool {
            SchTool::Select => "selecionar · arraste para mover",
            SchTool::Place(_) => "clique para colocar o componente",
            SchTool::Wire => "clique nos pontos do fio · direito termina",
            SchTool::Rotate => "clique num componente para girar 90°",
            SchTool::Delete => "clique num componente ou fio para apagar",
        };
        let srect = egui::Rect::from_min_max(egui::pos2(full.min.x, full.max.y - status_h), full.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(srect), |ui| {
            let left = cursor_mm.map(|(x, y)| format!("x {x:7.2}  y {y:7.2} mm · grade 2,5 mm")).unwrap_or_else(|| "x —  y — mm · grade 2,5 mm".into());
            crate::studios::chrome::status_bar(ui, &left, &format!("esquema · {hint}"), p);
        });

        ui.scope_builder(egui::UiBuilder::new().max_rect(side.shrink2(egui::vec2(2.0, 6.0))), |ui| {
            crate::studios::chrome::panel_head(ui, Some(crate::icons::TARGET), "propriedades", p);
            if let Some(i) = st.dev.sel_comp {
                if let Some(c) = st.dev.schematic.comps.get_mut(i) {
                    ui.horizontal(|ui| { ui.label(egui::RichText::new("ref").size(10.0).color(p.faint)); ui.add(egui::TextEdit::singleline(&mut c.reference).desired_width(56.0)); });
                    ui.horizontal(|ui| { ui.label(egui::RichText::new("valor").size(10.0).color(p.faint)); ui.add(egui::TextEdit::singleline(&mut c.value).desired_width(84.0)); });
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("x").size(10.0).color(p.faint));
                        ui.add(egui::DragValue::new(&mut c.x).speed(0.5));
                        ui.label(egui::RichText::new("y").size(10.0).color(p.faint));
                        ui.add(egui::DragValue::new(&mut c.y).speed(0.5));
                        if crate::kit::quiet(ui, Some(crate::icons::ROTATE_CW), "90°", p).clicked() { c.rotation = (c.rotation + 90) % 360; }
                    });
                }
            } else {
                ui.label(egui::RichText::new("escolha um componente no esquema").size(10.5).color(p.faint));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                crate::studios::chrome::panel_head(ui, Some(crate::icons::NETWORK), "netlist", p);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("{}", st.dev.schematic.netlist().nets.len())).monospace().size(9.5).color(p.faint));
                });
            });
            egui::ScrollArea::vertical().id_salt("dev-nets").max_height((ui.available_height() - 70.0).max(80.0)).show(ui, |ui| {
                for n in st.dev.schematic.netlist().nets {
                    let pins = n.pins.iter().map(|(r, p)| format!("{r}.{p}")).collect::<Vec<_>>().join(", ");
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(&n.name).size(10.5).color(if n.name == "GND" { p.muted } else { p.text }));
                        ui.label(egui::RichText::new(pins).monospace().size(9.0).color(p.faint));
                    });
                }
                if st.dev.schematic.labels.is_empty() {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Um rótulo (GND, VCC) liga fios e pinos pelo nome, como no KiCad.").size(9.5).color(p.faint));
                }
            });
            ui.add(egui::Slider::new(&mut st.dev.sch_zoom, 0.5..=2.5).text("zoom"));
            if let Some(s) = &st.dev.status {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(s).size(9.5).color(p.faint));
            }
        });
    }

    fn dev_board(&mut self, st: &mut Studio, ui: &mut egui::Ui, root: &Path) {
        let p = self.palette;
        let mut update = false;
        let mut drc = false;
        let mut export: Option<&str> = None;
        ui.horizontal(|ui| {
            ui.add_space(2.0);
            crate::studios::chrome::menu(ui, "arquivo", p, |ui| {
                if crate::kit::menu_item(ui, crate::icons::SAVE, "salvar .tpcb", p) {
                    let mut pkg = Package::new(NativeKind::Pcb, &st.dev.pcb.name, serde_json::to_value(&st.dev.pcb).unwrap_or_default());
                    if let Some(rel) = &st.dev.pcb_rel { pkg = pkg.with_source(rel); }
                    match pkg.save(&root.join("Dev/placa.tpcb")) { Ok(()) => st.dev.status = Some("Salvo em Dev/placa.tpcb".into()), Err(e) => st.dev.status = Some(e) }
                    ui.close();
                }
                if crate::kit::menu_item(ui, crate::icons::FOLDER_OPEN, "abrir .tpcb", p) {
                    if let Some(f) = rfd::FileDialog::new().add_filter("Techne PCB", &["tpcb"]).pick_file() {
                        match Package::load(&f).and_then(|p| serde_json::from_value::<Pcb>(p.content).map_err(|e| e.to_string())) {
                            Ok(p) => { st.dev.pcb = p; st.dev.drc.clear(); st.dev.status = Some(format!("Aberto: {}", f.display())); }
                            Err(e) => st.dev.status = Some(e),
                        }
                    }
                    ui.close();
                }
                crate::kit::menu_sep(ui, p);
                if crate::kit::menu_item(ui, crate::icons::UPLOAD, "abrir .kicad_pcb", p) {
                    if let Some(f) = rfd::FileDialog::new().add_filter("KiCad PCB", &["kicad_pcb"]).pick_file() {
                        match std::fs::read_to_string(&f).and_then(|t| from_kicad_pcb(&t, f.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default().as_ref()).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))) {
                            Ok(p) => { st.dev.pcb = p; st.dev.drc.clear(); st.dev.status = Some(format!("KiCad importado: {}", f.display())); }
                            Err(e) => st.dev.status = Some(format!("{e}")),
                        }
                    }
                    ui.close();
                }
                if crate::kit::menu_item(ui, crate::icons::DOWNLOAD, "exportar .kicad_pcb", p) { export = Some("kicad"); ui.close(); }
                crate::kit::menu_sep(ui, p);
                if crate::kit::menu_item(ui, crate::icons::DOWNLOAD, "Gerber F.Cu", p) { export = Some("gbr-top"); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::DOWNLOAD, "Gerber B.Cu", p) { export = Some("gbr-bot"); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::DOWNLOAD, "SVG da placa", p) { export = Some("svg"); ui.close(); }
            });
            crate::studios::chrome::menu(ui, "placa", p, |ui| {
                if crate::kit::menu_item(ui, crate::icons::REFRESH_CW, "atualizar do esquema", p) { update = true; ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::TRIANGLE_ALERT, "DRC (clearance e conexões)", p) { drc = true; ui.close(); }
                if crate::kit::menu_check(ui, st.dev.show_ratsnest, "ratsnest", p) { st.dev.show_ratsnest = !st.dev.show_ratsnest; ui.close(); }
                crate::kit::menu_sep(ui, p);
                if crate::kit::menu_item(ui, crate::icons::TRASH_2, "limpar trilhas e vias", p) {
                    st.dev.pcb.tracks.clear();
                    st.dev.pcb.vias.clear();
                    ui.close();
                }
            });
            crate::studios::chrome::menu(ui, "ver", p, |ui| {
                if crate::kit::menu_check(ui, st.dev.show_grid, "grade", p) { st.dev.show_grid = !st.dev.show_grid; ui.close(); }
                if crate::kit::menu_check(ui, st.dev.show_refs, "referências", p) { st.dev.show_refs = !st.dev.show_refs; ui.close(); }
                if crate::kit::menu_check(ui, st.dev.show_top, "camada F.Cu", p) { st.dev.show_top = !st.dev.show_top; ui.close(); }
                if crate::kit::menu_check(ui, st.dev.show_bottom, "camada B.Cu", p) { st.dev.show_bottom = !st.dev.show_bottom; ui.close(); }
                crate::kit::menu_sep(ui, p);
                if crate::kit::menu_item(ui, crate::icons::MAXIMIZE, "zoom 100%", p) { st.dev.pcb_zoom = 1.0; ui.close(); }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                if crate::kit::primary(ui, "atualizar do esquema", p).clicked() { update = true; }
                if crate::kit::button(ui, Some(crate::icons::TRIANGLE_ALERT), "DRC", p).clicked() { drc = true; }
            });
        });
        crate::kit::hairline(ui, p);
        if update { st.dev.update_pcb(); st.dev.save(root); }
        if drc { st.dev.drc(); }
        if let Some(k) = export { st.dev.export_board(root, k); }

        let full = ui.available_rect_before_wrap();
        let status_h = 20.0;
        let body = egui::Rect::from_min_max(full.min, egui::pos2(full.max.x, (full.max.y - status_h).max(full.min.y + 120.0)));
        let rail_w = 34.0;
        let side_w = 232.0;
        let rail = egui::Rect::from_min_max(body.min, egui::pos2(body.min.x + rail_w, body.max.y));
        let side = egui::Rect::from_min_max(egui::pos2(body.max.x - side_w, body.min.y), body.max);
        let col = egui::Rect::from_min_max(egui::pos2(rail.max.x + 4.0, body.min.y), egui::pos2(side.min.x - 6.0, body.max.y));
        let tabs = egui::Rect::from_min_max(col.min, egui::pos2(col.max.x, col.min.y + 24.0));
        let canvas = egui::Rect::from_min_max(egui::pos2(col.min.x, tabs.max.y + 2.0), col.max);
        ui.painter().vline(rail.max.x + 2.0, body.y_range(), egui::Stroke::new(1.0_f32, p.border));
        ui.painter().vline(side.min.x - 3.0, body.y_range(), egui::Stroke::new(1.0_f32, p.border));
        let mut rail_click = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(rail), |ui| {
            rail_click = crate::studios::chrome::tool_rail(ui, &[
                (crate::icons::MOUSE_POINTER_2, "selecionar"),
                (crate::icons::SPLINE, "trilha"),
                (crate::icons::CIRCLE_DOT, "via"),
                (crate::icons::TRASH_2, "apagar"),
            ], Some(match st.dev.pcb_tool { PcbTool::Select => 0, PcbTool::Route => 1, PcbTool::Via => 2, PcbTool::Delete => 3 }), p);
        });
        if let Some(i) = rail_click {
            st.dev.pcb_tool = match i { 1 => PcbTool::Route, 2 => PcbTool::Via, 3 => PcbTool::Delete, _ => PcbTool::Select };
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(tabs.shrink2(egui::vec2(1.0, 2.0))), |ui| {
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                if crate::kit::chip(ui, Some(crate::icons::LAYERS), "F.Cu", st.dev.pcb_layer == Layer::Top, p).clicked() { st.dev.pcb_layer = Layer::Top; }
                if crate::kit::chip(ui, Some(crate::icons::LAYERS), "B.Cu", st.dev.pcb_layer == Layer::Bottom, p).clicked() { st.dev.pcb_layer = Layer::Bottom; }
                if crate::kit::chip(ui, Some(crate::icons::TYPE), "F.SilkS", st.dev.show_refs, p).clicked() { st.dev.show_refs = !st.dev.show_refs; }
                if crate::kit::chip(ui, Some(crate::icons::SQUARE_DASHED), "Edge.Cuts", st.dev.show_grid, p).clicked() { st.dev.show_grid = !st.dev.show_grid; }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("{:.0} × {:.0} mm", st.dev.pcb.width, st.dev.pcb.height)).monospace().size(9.5).color(p.faint));
                });
            });
        });
        ui.painter().hline(tabs.x_range(), tabs.bottom(), egui::Stroke::new(1.0_f32, p.border));
        ui.painter().rect_filled(canvas, 4.0, p.code_bg);
        let s = pcb_scale(canvas, &st.dev.pcb, st.dev.pcb_zoom);
        let o = pcb_origin(canvas, &st.dev.pcb, s);
        let board = egui::Rect::from_min_size(o, egui::vec2(st.dev.pcb.width * s, st.dev.pcb.height * s));
        ui.painter().rect_filled(board, 2.0, egui::Color32::from_rgb(0x0f, 0x3d, 0x2e));
        ui.painter().rect_stroke(board, 2.0, egui::Stroke::new(1.2_f32, p.accent_strong), egui::StrokeKind::Inside);
        if st.dev.show_grid {
            let grid = egui::Color32::from_rgba_unmultiplied(0xd9, 0xd4, 0xc5, 26);
            let mut gx = 0.0;
            while gx <= st.dev.pcb.width + 0.01 {
                let x = pcb_to_screen(gx, 0.0, canvas, &st.dev.pcb, st.dev.pcb_zoom).x;
                ui.painter().vline(x, board.y_range(), egui::Stroke::new(0.5_f32, grid));
                gx += 2.5;
            }
            let mut gy = 0.0;
            while gy <= st.dev.pcb.height + 0.01 {
                let y = pcb_to_screen(0.0, gy, canvas, &st.dev.pcb, st.dev.pcb_zoom).y;
                ui.painter().hline(board.x_range(), y, egui::Stroke::new(0.5_f32, grid));
                gy += 2.5;
            }
        }
        if st.dev.show_top || st.dev.show_bottom {
            for (x, y, pad, f) in st.dev.pcb.pad_worlds() {
                let c = pcb_to_screen(x, y, canvas, &st.dev.pcb, st.dev.pcb_zoom);
                let r = egui::Rect::from_center_size(c, egui::vec2(pad.w * s, pad.h * s));
                ui.painter().rect_filled(r, 1.0, egui::Color32::from_rgb(0xd9, 0xd4, 0xc5));
                ui.painter().rect_stroke(r, 1.0, egui::Stroke::new(0.6_f32, p.text), egui::StrokeKind::Inside);
                let _ = f;
            }
        }
        for t in &st.dev.pcb.tracks {
            if (t.layer == Layer::Top && !st.dev.show_top) || (t.layer == Layer::Bottom && !st.dev.show_bottom) { continue; }
            let a = pcb_to_screen(t.a.0, t.a.1, canvas, &st.dev.pcb, st.dev.pcb_zoom);
            let b = pcb_to_screen(t.b.0, t.b.1, canvas, &st.dev.pcb, st.dev.pcb_zoom);
            let col = if t.layer == Layer::Top { egui::Color32::from_rgb(0xc9, 0xa2, 0x27) } else { egui::Color32::from_rgb(0x60, 0x90, 0xd0) };
            ui.painter().line_segment([a, b], egui::Stroke::new((t.width * s).max(1.0), col));
        }
        for v in &st.dev.pcb.vias {
            let c = pcb_to_screen(v.x, v.y, canvas, &st.dev.pcb, st.dev.pcb_zoom);
            ui.painter().circle_filled(c, (v.size * s / 2.0).max(2.0), p.text);
            ui.painter().circle_filled(c, (v.drill * s / 2.0).max(1.0), p.code_bg);
        }
        if st.dev.show_ratsnest {
            for (a, b, _) in st.dev.pcb.ratsnest() {
                let a = pcb_to_screen(a.0, a.1, canvas, &st.dev.pcb, st.dev.pcb_zoom);
                let b = pcb_to_screen(b.0, b.1, canvas, &st.dev.pcb, st.dev.pcb_zoom);
                ui.painter().line_segment([a, b], egui::Stroke::new(0.7_f32, p.faint));
            }
        }
        if st.dev.show_refs {
            for f in &st.dev.pcb.footprints {
                let c = pcb_to_screen(f.x, f.y, canvas, &st.dev.pcb, st.dev.pcb_zoom);
                ui.painter().text(c + egui::vec2(0.0, -3.0), egui::Align2::CENTER_BOTTOM, &f.reference, egui::FontId::proportional(8.5), p.text);
            }
        }
        let resp = ui.interact(canvas, egui::Id::new("dev-board"), egui::Sense::click_and_drag());
        let mut cursor_mm = None;
        if let Some(pos) = resp.interact_pointer_pos() {
            let (mx, my) = pcb_to_mm(pos, canvas, &st.dev.pcb, st.dev.pcb_zoom);
            cursor_mm = Some((snap(mx, 1.25), snap(my, 1.25)));
            match st.dev.pcb_tool {
                PcbTool::Select => {
                    if resp.clicked() {
                        let mut best = None;
                        for (i, f) in st.dev.pcb.footprints.iter().enumerate() {
                            let d = ((f.x - mx).powi(2) + (f.y - my).powi(2)).sqrt();
                            if d < 10.0 && best.is_none_or(|(bd, _)| d < bd) { best = Some((d, i)); }
                        }
                        st.dev.sel_fp = best.map(|(_, i)| i);
                    }
                    if resp.drag_started() { if let Some(i) = st.dev.sel_fp { let f = &st.dev.pcb.footprints[i]; st.dev.drag_fp = Some((i, pos, f.x, f.y)); } }
                    if resp.dragged() {
                        if let Some((i, start, ox, oy)) = &st.dev.drag_fp {
                            let d = pos - *start;
                            if let Some(f) = st.dev.pcb.footprints.get_mut(*i) { f.x = snap(*ox + d.x / s, 1.25); f.y = snap(*oy + d.y / s, 1.25); }
                        }
                    }
                    if resp.drag_stopped() { st.dev.drag_fp = None; }
                }
                PcbTool::Route => {
                    if resp.clicked() {
                        let (sx, sy) = (snap(mx, 1.25), snap(my, 1.25));
                        let pad = st.dev.pcb.pad_worlds().into_iter().find(|(x, y, _, _)| ((x - mx).powi(2) + (y - my).powi(2)).sqrt() < 3.0);
                        if let Some((x, y, p, _)) = pad { if !p.net.is_empty() { st.dev.route_net = p.net.clone(); } let _ = (x, y); }
                        match st.dev.route_start {
                            None => st.dev.route_start = Some((sx, sy)),
                            Some(a) => {
                                st.dev.pcb.tracks.push(Track { a, b: (sx, sy), width: 0.25, layer: st.dev.pcb_layer, net: st.dev.route_net.clone() });
                                st.dev.route_start = Some((sx, sy));
                            }
                        }
                    }
                    if resp.secondary_clicked() { st.dev.route_start = None; st.dev.route_net.clear(); }
                }
                PcbTool::Via => {
                    if resp.clicked() {
                        let (x, y) = (snap(mx, 1.25), snap(my, 1.25));
                        st.dev.pcb.vias.push(Via { x, y, size: 0.8, drill: 0.4, net: st.dev.route_net.clone() });
                    }
                }
                PcbTool::Delete => {
                    if resp.clicked() {
                        let mut best = None;
                        for (i, t) in st.dev.pcb.tracks.iter().enumerate() {
                            let d = dist_seg((mx, my), t.a, t.b);
                            if d < 2.0 && best.is_none_or(|(bd, _)| d < bd) { best = Some((d, i)); }
                        }
                        if let Some((_, i)) = best { st.dev.pcb.tracks.remove(i); }
                    }
                }
            }
        }
        if let Some(a) = st.dev.route_start {
            let pa = pcb_to_screen(a.0, a.1, canvas, &st.dev.pcb, st.dev.pcb_zoom);
            if let Some(pos) = resp.hover_pos() { ui.painter().line_segment([pa, pos], egui::Stroke::new(1.0_f32, p.accent_strong)); }
        }
        let srect = egui::Rect::from_min_max(egui::pos2(full.min.x, full.max.y - status_h), full.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(srect), |ui| {
            let left = cursor_mm.map(|(x, y)| format!("x {x:7.2}  y {y:7.2} mm · snap 1,25 mm")).unwrap_or_else(|| "x —  y — mm · snap 1,25 mm".into());
            let layer = if st.dev.pcb_layer == Layer::Top { "F.Cu" } else { "B.Cu" };
            crate::studios::chrome::status_bar(ui, &left, &format!("{layer} · {}×{} mm · {}% · {} trilhas", st.dev.pcb.width, st.dev.pcb.height, (st.dev.pcb_zoom * 100.0).round(), st.dev.pcb.tracks.len()), p);
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(side.shrink2(egui::vec2(2.0, 6.0))), |ui| {
            crate::studios::chrome::panel_head(ui, Some(crate::icons::COMPONENT), "aparência", p);
            crate::kit::section(ui, "camadas", p);
            for (name, color, on) in [
                ("F.Cu", egui::Color32::from_rgb(0xc9, 0xa2, 0x27), st.dev.show_top),
                ("B.Cu", egui::Color32::from_rgb(0x60, 0x90, 0xd0), st.dev.show_bottom),
            ] {
                ui.horizontal(|ui| {
                    crate::studios::chrome::swatch(ui, color);
                    ui.label(egui::RichText::new(name).size(11.0).color(p.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::studios::chrome::eye(ui, on, p).clicked() {
                            if name == "F.Cu" { st.dev.show_top = !st.dev.show_top; } else { st.dev.show_bottom = !st.dev.show_bottom; }
                        }
                    });
                });
            }
            crate::kit::section(ui, "sobreposições", p);
            for (label, on) in [("ratsnest", &mut st.dev.show_ratsnest), ("referências", &mut st.dev.show_refs), ("grade", &mut st.dev.show_grid)] {
                ui.horizontal(|ui| {
                    crate::kit::toggle(ui, on, p);
                    ui.label(egui::RichText::new(label).size(10.5).color(p.muted));
                });
            }
            ui.add(egui::Slider::new(&mut st.dev.pcb_zoom, 0.5..=3.0).text("zoom"));
            ui.separator();
            crate::studios::chrome::panel_head(ui, Some(crate::icons::TARGET), "seleção", p);
            if let Some(i) = st.dev.sel_fp {
                if let Some(f) = st.dev.pcb.footprints.get_mut(i) {
                    ui.horizontal(|ui| { ui.label("ref"); ui.add(egui::TextEdit::singleline(&mut f.reference).desired_width(55.0)); ui.label("x"); ui.add(egui::DragValue::new(&mut f.x).speed(0.5)); ui.label("y"); ui.add(egui::DragValue::new(&mut f.y).speed(0.5)); });
                }
            }
            ui.label(egui::RichText::new(format!("{} pegadas · {} pads · {} trilhas · {} vias", st.dev.pcb.footprints.len(), st.dev.pcb.pad_worlds().len(), st.dev.pcb.tracks.len(), st.dev.pcb.vias.len())).size(10.5).color(p.faint));
            ui.separator();
            crate::kit::section(ui, "DRC", p);
            if st.dev.drc.is_empty() { ui.label(egui::RichText::new("rode o DRC para conferir clearances e conexões.").size(10.5).color(p.faint)); }
            for e in &st.dev.drc {
                ui.label(egui::RichText::new(&e.text).size(10.0).color(if e.error { p.error } else { p.muted }));
            }
            ui.separator();
            ui.label(egui::RichText::new("Rota: clique no pad de origem, clique nos pontos e no pad de destino. Botão direito termina. Via fura a placa. KiCad/Gerber/SVG saem em Dev/placas.").size(10.0).color(p.faint));
        });
    }

    fn dev_motor(&mut self, st: &mut Studio, ui: &mut egui::Ui) {
        let p = self.palette;
        if st.dev.motor.tx.is_none() {
            let root = self.vault.as_ref().map(|v| v.root.clone());
            let found = st.dev.motor.model.clone().or_else(|| root.and_then(|r| find_model(&r)));
            if let Some(m) = found {
                start_motor(&mut st.dev.motor, m);
            }
        }
        let mut frame = None;
        if let Some(rx) = &st.dev.motor.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    MotorMsg::Frame(w, h, px) => frame = Some((w, h, px)),
                    MotorMsg::Status(s) => st.dev.motor.status = s,
                }
            }
        }
        if let Some((w, h, px)) = frame {
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
            st.dev.motor.tex = Some(ui.ctx().load_texture("motor-preview", img, egui::TextureOptions::LINEAR));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("motor").font(crate::kit::medium(13.0)).color(p.text));
            ui.label(egui::RichText::new("fluidos estáveis, volume e rasterizador — tudo em CPU").size(11.0).color(p.faint));
        });
        ui.add_space(6.0);
        let mut cmd: Option<MotorCmd> = None;
        let mut open_model = false;
        let names: Vec<String> = st.dev.motor_scene_names();
        ui.horizontal(|ui| {
            if crate::kit::button(ui, Some(crate::icons::FOLDER_OPEN), "abrir .glb", p).clicked() {
                open_model = true;
            }
            egui::ComboBox::from_id_salt("motor-scene").width(170.0)
                .selected_text(names.get(st.dev.motor.scene).cloned().unwrap_or_default())
                .show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        if ui.selectable_label(st.dev.motor.scene == i, n).clicked() {
                            st.dev.motor.scene = i;
                            cmd = Some(MotorCmd::Scene(i));
                        }
                    }
                });
            let label = if st.dev.motor.playing { "pausar" } else { "tocar" };
            if crate::kit::button(ui, Some(crate::icons::PLAY), label, p).clicked() {
                st.dev.motor.playing = !st.dev.motor.playing;
                cmd = Some(MotorCmd::Play(st.dev.motor.playing));
            }
            if crate::kit::primary(ui, "exportar filme", p).clicked() {
                if let Some(path) = rfd::FileDialog::new().set_file_name("andromeda-motor.mp4").add_filter("mp4", &["mp4"]).save_file() {
                    cmd = Some(MotorCmd::Export(path));
                }
            }
        });
        if open_model {
            if let Some(path) = rfd::FileDialog::new().add_filter("glTF", &["glb"]).pick_file() {
                st.dev.motor.model = Some(path.clone());
                start_motor(&mut st.dev.motor, path);
            }
        }
        if let Some(c) = cmd {
            if let Some(tx) = &st.dev.motor.tx { let _ = tx.send(c); }
        }
        if !st.dev.motor.status.is_empty() {
            ui.label(egui::RichText::new(&st.dev.motor.status).size(11.0).color(p.faint));
        }
        ui.add_space(4.0);
        crate::kit::hairline(ui, p);
        ui.add_space(4.0);
        let avail = ui.available_size();
        let (rect, _) = ui.allocate_exact_size(avail, egui::Sense::hover());
        ui.painter().rect_filled(rect, 0.0, egui::Color32::from_rgb(0x10, 0x11, 0x14));
        if let Some(tex) = &st.dev.motor.tex {
            let s = tex.size_vec2();
            let scale = (rect.width() / s.x).min(rect.height() / s.y);
            let size = egui::vec2(s.x * scale, s.y * scale);
            let dst = egui::Rect::from_center_size(rect.center(), size);
            ui.painter().image(tex.id(), dst, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            ui.painter().rect_stroke(dst, 0.0, egui::Stroke::new(1.0_f32, p.border), egui::StrokeKind::Outside);
        } else {
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "abra um .glb para a simulação", egui::FontId::proportional(13.0), p.faint);
        }
    }

    /// The game tool: a sprite light that ends as a PNG, a normal map and a
    /// shader the project can paste into its renderer.
    fn dev_game(&mut self, st: &mut Studio, ui: &mut egui::Ui, root: &std::path::Path) {
        let p = self.palette;
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(crate::kit::icon(crate::icons::SUN, 15.0).color(p.muted));
            ui.label(egui::RichText::new("jogo · luz de sprite").font(crate::kit::medium(13.0)).color(p.text));
            ui.label(egui::RichText::new("rim light, normal map e shader para o jogo").size(11.0).color(p.faint));
        });
        ui.add_space(6.0);
        let full = ui.available_rect_before_wrap();
        let left_w = (full.width() * 0.42).clamp(340.0, 440.0);
        let left = egui::Rect::from_min_max(full.min, egui::pos2(full.min.x + left_w, full.max.y));
        let right = egui::Rect::from_min_max(egui::pos2(left.max.x + 10.0, full.min.y), full.max);
        ui.painter().vline(left.max.x + 4.0, full.y_range(), egui::Stroke::new(1.0_f32, p.border));
        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
            ui.set_max_width(left_w - 4.0);
            egui::ScrollArea::vertical().id_salt("game-light").auto_shrink([false, false]).show(ui, |ui| {
                st.dev.light.ui(ui, p, root, crate::studios::light::Purpose::Game);
            });
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
            ui.set_max_width(right.width());
            egui::ScrollArea::vertical().id_salt("game-shader").auto_shrink([false, false]).show(ui, |ui| {
                crate::kit::section(ui, "o shader", p);
                ui.horizontal_wrapped(|ui| {
                    if crate::kit::button(ui, Some(crate::icons::COPY), "copiar GLSL", p).clicked() {
                        ui.ctx().copy_text(techne_core::sprite_light::shader_glsl());
                        st.dev.status = Some("shader copiado".into());
                    }
                    if crate::kit::button(ui, Some(crate::icons::SAVE), "salvar em Modelos", p).clicked() {
                        let dir = root.join("Modelos");
                        let _ = std::fs::create_dir_all(&dir);
                        match std::fs::write(dir.join("rim-light.glsl"), techne_core::sprite_light::shader_glsl()) {
                            Ok(()) => st.dev.status = Some("Modelos/rim-light.glsl".into()),
                            Err(e) => st.dev.status = Some(e.to_string()),
                        }
                    }
                });
                let shader = techne_core::sprite_light::shader_glsl();
                ui.add_space(4.0);
                let mut view = shader.clone();
                ui.add(egui::TextEdit::multiline(&mut view).code_editor().interactive(false).desired_width(f32::INFINITY).desired_rows(18));
                crate::kit::section(ui, "como usar", p);
                ui.label(egui::RichText::new("1. O PNG do sprite sai com alfa; o normal map gerado usa OpenGL (verde para cima).\n2. No shader, u_light é a direção da luz em xy; u_behind é max(0, -light.z).\n3. Um normal map DirectX precisa de u_flip_green = true (ou da opção no painel).\n4. O mesmo efeito aparece no cinema, no inspector da camada, como rim light.").size(10.5).color(p.muted));
            });
        });
    }

    fn dev_sim(&mut self, st: &mut Studio, ui: &mut egui::Ui) {
        let p = self.palette;
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("malha DC").font(crate::kit::medium(13.0)).color(p.text));
            ui.label(egui::RichText::new("nó 0 é o terra; resistores em ohm, fontes em volt").size(11.0).color(p.faint));
        });
        ui.add_space(6.0);
        let mut remove = None;
        egui::Grid::new("circuit-parts").num_columns(5).spacing([10.0, 6.0]).striped(true).show(ui, |ui| {
            ui.label(egui::RichText::new("componente").size(11.0).color(p.faint));
            ui.label(egui::RichText::new("nó A").size(11.0).color(p.faint));
            ui.label(egui::RichText::new("nó B").size(11.0).color(p.faint));
            ui.label(egui::RichText::new("valor").size(11.0).color(p.faint));
            ui.label("");
            ui.end_row();
            for (i, part) in st.dev.circuit.parts.iter_mut().enumerate() {
                let fonte = matches!(part, Part::Fonte { .. });
                egui::ComboBox::from_id_salt(("tipo", i)).width(96.0).selected_text(if fonte { "fonte" } else { "resistor" }).show_ui(ui, |ui| {
                    if ui.selectable_label(!fonte, "resistor").clicked() { if let Part::Fonte { a, b, .. } = *part { *part = Part::Resistor { a, b, ohms: 1000.0 }; } }
                    if ui.selectable_label(fonte, "fonte").clicked() { if let Part::Resistor { a, b, .. } = *part { *part = Part::Fonte { a, b, volts: 5.0 }; } }
                });
                let (mut a, mut b, mut v) = match *part { Part::Resistor { a, b, ohms } => (a, b, ohms), Part::Fonte { a, b, volts } => (a, b, volts) };
                if ui.add(egui::DragValue::new(&mut a).range(0..=st.dev.circuit.nodes.saturating_sub(1))).changed() { match part { Part::Resistor { a: x, .. } | Part::Fonte { a: x, .. } => *x = a } }
                if ui.add(egui::DragValue::new(&mut b).range(0..=st.dev.circuit.nodes.saturating_sub(1))).changed() { match part { Part::Resistor { b: x, .. } | Part::Fonte { b: x, .. } => *x = b } }
                if ui.add(egui::DragValue::new(&mut v).speed(if fonte { 0.1 } else { 10.0 }).suffix(if fonte { " V" } else { " Ω" })).changed() { match part { Part::Resistor { ohms, .. } => *ohms = v.max(0.001), Part::Fonte { volts, .. } => *volts = v } }
                if ui.button("×").clicked() { remove = Some(i); }
                ui.end_row();
            }
        });
        if let Some(i) = remove { st.dev.circuit.parts.remove(i); st.dev.solution = None; }
        ui.horizontal(|ui| {
            if crate::kit::button(ui, Some(crate::icons::PLUS), "resistor", p).clicked() { let n = st.dev.circuit.nodes.max(2); st.dev.circuit.parts.push(Part::Resistor { a: 1, b: n - 1, ohms: 1000.0 }); }
            if crate::kit::button(ui, Some(crate::icons::ZAP), "fonte", p).clicked() { st.dev.circuit.parts.push(Part::Fonte { a: 1, b: 0, volts: 5.0 }); }
            let mut nodes = st.dev.circuit.nodes;
            if ui.add(egui::DragValue::new(&mut nodes).range(2..=16).prefix("nós ")).changed() { st.dev.circuit.nodes = nodes; }
            if crate::kit::primary(ui, "calcular", p).clicked() {
                match solve(&st.dev.circuit) { Ok(s) => { st.dev.solution = Some(s); st.dev.circuit_error = None; } Err(e) => { st.dev.circuit_error = Some(e); st.dev.solution = None; } }
            }
        });
        if let Some(e) = &st.dev.circuit_error { ui.label(egui::RichText::new(e).size(12.0).color(p.error)); }
        if let Some(s) = &st.dev.solution {
            ui.add_space(8.0);
            crate::kit::section(ui, "tensões nos nós", p);
            ui.horizontal_wrapped(|ui| { for (i, v) in s.volts.iter().enumerate() { ui.label(egui::RichText::new(format!("nó {i}: {v:.3} V")).monospace().size(12.0).color(p.text)); ui.add_space(12.0); } });
            ui.add_space(4.0);
            crate::kit::section(ui, "corrente e potência", p);
            for (i, part) in st.dev.circuit.parts.iter().enumerate() {
                if let (Some(a), Some(w)) = (s.amps.get(i), s.watts.get(i)) { let (na, nb) = part.nodes(); ui.label(egui::RichText::new(format!("#{}  {}→{}  {:.4} A  ·  {:.4} W", i + 1, na, nb, a, w)).monospace().size(11.5).color(p.muted)); }
            }
        }
    }
}

fn dist_seg(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let ab = (b.0 - a.0, b.1 - a.1);
    let ap = (p.0 - a.0, p.1 - a.1);
    let l = ab.0 * ab.0 + ab.1 * ab.1;
    if l < 1e-9 { return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt(); }
    let t = ((ap.0 * ab.0 + ap.1 * ab.1) / l).clamp(0.0, 1.0);
    ((p.0 - (a.0 + ab.0 * t)).powi(2) + (p.1 - (a.1 + ab.1 * t)).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_editor_abre_e_salva_no_projeto() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("main.rs"), "fn main() {}\n").unwrap();
        let mut dev = Dev::default();
        dev.folder = Some(d.path().to_path_buf());
        dev.list_files();
        assert!(dev.files.contains(&"main.rs".to_string()));
        dev.open_file("main.rs");
        dev.text = "fn main() { println!(\"oi\"); }\n".into();
        dev.dirty = true;
        dev.save_file();
        assert!(std::fs::read_to_string(d.path().join("main.rs")).unwrap().contains("oi"));
        dev.new_file = "src/novo.rs".into();
        dev.new_file();
        assert!(d.path().join("src/novo.rs").is_file());
    }

    #[test]
    fn o_projeto_roda_um_comando_e_mostra_a_saida() {
        let d = tempfile::tempdir().unwrap();
        let mut dev = Dev::default();
        dev.folder = Some(d.path().to_path_buf());
        dev.command = "printf techne".into();
        dev.run();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while dev.running.is_some() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let Some(rx) = &dev.running else { break };
            loop {
                match rx.try_recv() {
                    Ok(s) => dev.output.push_str(&s),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => { dev.running = None; break; }
                }
            }
        }
        assert!(dev.output.contains("techne"), "{}", dev.output);
        assert!(dev.output.contains("fim"), "{}", dev.output);
    }

    #[test]
    fn a_placa_sai_do_esquema() {
        let mut dev = Dev::default();
        dev.update_pcb();
        assert_eq!(dev.pcb.footprints.len(), dev.schematic.comps.len());
        assert!(dev.pcb.pad_worlds().iter().any(|(_, _, p, _)| p.net == "GND"));
    }
}

impl Dev {
    pub fn motor_scene_names(&self) -> Vec<String> {
        techne_core::engine::default_scenes().iter().map(|s| s.look.label.clone()).collect()
    }
}

fn find_model(root: &Path) -> Option<PathBuf> {
    let candidates = [
        root.join("../arte/andromeda/modelos/Andromeda_Kid.glb"),
        PathBuf::from("/Users/omena/Documents/Lady of Steel/arte/andromeda/modelos/Andromeda_Kid.glb"),
    ];
    candidates.into_iter().find(|p| p.exists())
}

/// The worker owns the engine: the UI never blocks on a frame.
fn start_motor(motor: &mut Motor, model: PathBuf) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<MotorCmd>();
    let (msg_tx, msg_rx) = mpsc::channel::<MotorMsg>();
    motor.tx = Some(cmd_tx);
    motor.rx = Some(msg_rx);
    motor.model = Some(model.clone());
    motor.status = "carregando…".into();
    let (w, h) = motor.size;
    std::thread::spawn(move || {
        let mut engine = techne_core::engine::Engine::new(techne_core::engine::load_glb(&model));
        let mut playing = true;
        let mut last = std::time::Instant::now();
        loop {
            while let Ok(c) = cmd_rx.try_recv() {
                match c {
                    MotorCmd::Scene(i) => engine.set_scene(i),
                    MotorCmd::Play(b) => playing = b,
                    MotorCmd::Shot => {}
                    MotorCmd::Export(path) => {
                        let _ = msg_tx.send(MotorMsg::Status("exportando o filme…".into()));
                        let dir = std::env::temp_dir().join("techne-motor-film");
                        let _ = std::fs::remove_dir_all(&dir);
                        let mut fresh = techne_core::engine::Engine::new(techne_core::engine::load_glb(&model));
                        let done = techne_core::engine::film::render_film(&mut fresh, &dir, 1280, 720, 0, usize::MAX, |_, _| {});
                        let status = match done {
                            Ok(_) => {
                                let out = path.to_string_lossy().to_string();
                                let st = std::process::Command::new("ffmpeg")
                                    .args(["-y", "-v", "error", "-framerate", "30", "-i"])
                                    .arg(dir.join("%05d.ppm"))
                                    .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "19", "-movflags", "+faststart", &out])
                                    .status();
                                match st {
                                    Ok(s) if s.success() => format!("filme em {out}"),
                                    _ => "o ffmpeg falhou (instale com brew install ffmpeg)".to_string(),
                                }
                            }
                            Err(e) => format!("erro ao renderizar: {e}"),
                        };
                        let _ = msg_tx.send(MotorMsg::Status(status));
                    }
                }
            }
            let now = std::time::Instant::now();
            let dt = now.duration_since(last).as_secs_f32().min(0.2);
            last = now;
            if playing {
                engine.update(dt);
            }
            let f = engine.frame(w, h, &techne_core::engine::Compose { split: true, labels: true, exposure: 1.0 });
            if msg_tx.send(MotorMsg::Frame(w, h, f.rgba)).is_err() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    });
}
