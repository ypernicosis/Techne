//! Modelagem: the Blender-shaped half of the visual studio.
//!
//! Two modes, one object at a time, a left tool rail, a viewport, an outliner
//! and a properties stack. Object mode edits transforms and modifiers; edit
//! mode edits the BMesh cage with vertex/edge/face selection. The engine lives
//! in `techne_core::model`; this file is the hand.

use crate::app::App;
use crate::icons;
use crate::kit;
use crate::studios::Studio;
use eframe::egui;
use egui::{Color32, RichText, Sense};
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use techne_core::character::{self as lowpoly, HairSpec, HeadSpec};
use techne_core::lace::{self, Fabric, LaceDoc, Material as LaceMaterial, Style};
use techne_core::model::bmesh::{BMesh, Element};
use techne_core::model::io;
use techne_core::model::modifiers::Modifier;
use techne_core::model::render::{self, Camera, MeshView, Options};
use techne_core::model::scene::{Main, ObjectKind, ObjectMode, Primitive, Scene};
use motor::math::{v3, V3};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    Move,
    Rotate,
    Scale,
    Extrude,
    Inset,
    LoopCut,
}

impl Tool {
    pub const ALL: [Tool; 7] = [Tool::Select, Tool::Move, Tool::Rotate, Tool::Scale, Tool::Extrude, Tool::Inset, Tool::LoopCut];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "selecionar",
            Tool::Move => "mover",
            Tool::Rotate => "girar",
            Tool::Scale => "escalar",
            Tool::Extrude => "extrudar",
            Tool::Inset => "inset",
            Tool::LoopCut => "corte em anel",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Tool::Select => icons::SQUARE_DASHED,
            Tool::Move => icons::MOVE,
            Tool::Rotate => icons::ROTATE_CCW,
            Tool::Scale => icons::MAXIMIZE_2,
            Tool::Extrude => icons::ARROW_UP,
            Tool::Inset => icons::SQUARE,
            Tool::LoopCut => icons::SPLIT,
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Tool::Select => "Selecionar (1). Shift soma; clique no vazio tira a seleção",
            Tool::Move => "Mover (G). Arraste o eixo do gizmo ou a seleção",
            Tool::Rotate => "Girar (R). Arraste em volta do centro",
            Tool::Scale => "Escalar (S). Arraste para longe ou perto",
            Tool::Extrude => "Extrudar (E). Arraste para cima para levantar a face",
            Tool::Inset => "Inset (I). Arraste para dentro para encolher a face",
            Tool::LoopCut => "Corte em anel (Ctrl+R). Clique numa aresta de quads",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Panel {
    #[default]
    Object,
    Modifier,
    Material,
    Scene,
}

/// A reference picture drawn behind the viewport. The image library (and the
/// Pinterest import behind it) feeds this, so both visual modes use it.
pub struct Reference {
    pub name: String,
    pub path: PathBuf,
    pub tex: egui::TextureHandle,
    pub w: u32,
    pub h: u32,
}

enum DragKind {
    Transform {
        object: bool,
        elem: Element,
        mode: Tool,
        orig_verts: Vec<(u32, V3)>,
        orig_objs: Vec<(u32, techne_core::model::Transform)>,
        center: V3,
    },
    Extrude {
        obj: u32,
        orig: BMesh,
    },
    Inset {
        obj: u32,
        orig: BMesh,
    },
}

struct Drag {
    kind: DragKind,
    start: egui::Pos2,
    axis: Option<usize>,
    value: f32,
}

pub struct Model {
    pub scene: Scene,
    pub tool: Tool,
    pub camera: Camera,
    pub panel: Panel,
    pub prim_size: f32,
    pub bevel_width: f32,
    pub inset_amount: f32,
    pub wire: bool,
    pub show_grid: bool,
    pub show_axes: bool,
    pub snap: bool,
    /// Mirrors the palette's dark flag for the rasterizer's grid colours.
    pub dark: bool,
    pub reference: Option<Reference>,
    pub show_reference: bool,
    pub ref_opacity: f32,
    pub status: String,
    pub error: Option<String>,
    pub help: bool,
    pub name: String,
    /// The last `.tmodel` written or opened, as a vault-relative path.
    pub rel: Option<String>,
    pub hover_edge: Option<usize>,
    pub character_report: Option<String>,
    view_tex: Option<(u64, egui::TextureHandle)>,
    selection_rev: u64,
    drag: Option<Drag>,
}

impl Default for Model {
    fn default() -> Self {
        let mut scene = Scene::default();
        let cube = scene.main.add_primitive(Primitive::Cube, 2.0);
        scene.main.select_only(cube);
        let demo = std::env::var("TECHNE_MODEL_DEMO").is_ok();
        if demo {
            scene.main.delete_object(cube);
            let torus = scene.main.add_primitive(Primitive::Torus, 2.6);
            scene.main.add_modifier(torus, Modifier::Subsurf { levels: 1 });
            scene.main.select_only(torus);
            scene.main.clear_history();
        }
        scene.edit_object = None;
        Model {
            scene,
            tool: Tool::Select,
            camera: Camera { distance: 7.0, ..Camera::default() },
            panel: if demo { Panel::Modifier } else { Panel::Object },
            prim_size: 2.0,
            bevel_width: 0.12,
            inset_amount: 0.2,
            wire: false,
            show_grid: true,
            show_axes: true,
            snap: false,
            dark: true,
            reference: None,
            show_reference: true,
            ref_opacity: 0.35,
            status: String::new(),
            error: None,
            help: false,
            name: "modelo".into(),
            rel: None,
            hover_edge: None,
            character_report: None,
            view_tex: None,
            selection_rev: 1,
            drag: None,
        }
    }
}

impl Model {
    fn touch(&mut self, geometry: bool) {
        if geometry {
            self.scene.main.touch_geometry();
        } else {
            self.scene.main.touch_transform();
        }
        self.selection_rev += 1;
        self.view_tex = None;
    }

    fn touch_select(&mut self) {
        self.selection_rev += 1;
        self.view_tex = None;
    }

    fn active(&self) -> Option<u32> {
        self.scene.edit_object.or_else(|| self.scene.main.active_object_id())
    }

    fn elem(&self) -> Element {
        self.scene.elem
    }

    fn selection_center(&self) -> Option<(V3, V3)> {
        // (local, world)
        if self.scene.mode == ObjectMode::Edit {
            let id = self.scene.edit_object?;
            let obj = self.scene.main.object(id)?;
            let bm = self.scene.main.object_mesh(id)?;
            let verts = bm.selected_vertices_for(self.elem());
            let mut c = V3::default();
            let n = if verts.is_empty() {
                if bm.verts.is_empty() {
                    return None;
                }
                for v in &bm.verts {
                    c += v.co;
                }
                bm.verts.len()
            } else {
                for v in &verts {
                    c += bm.verts[*v as usize].co;
                }
                verts.len()
            };
            let local = c * (1.0 / n as f32);
            Some((local, obj.transform.matrix().point(local)))
        } else {
            let ids = if self.scene.main.selected_objects().is_empty() {
                self.scene.main.active_object_id().into_iter().collect::<Vec<_>>()
            } else {
                self.scene.main.selected_objects()
            };
            if ids.is_empty() {
                return None;
            }
            let mut c = V3::default();
            for id in &ids {
                if let Some(o) = self.scene.main.object(*id) {
                    c += o.transform.location;
                }
            }
            let world = c * (1.0 / ids.len() as f32);
            let local = if let Some(id) = self.scene.main.active_object_id() {
                if let Some(o) = self.scene.main.object(id) {
                    o.transform.matrix().inverse().point(world)
                } else {
                    world
                }
            } else {
                world
            };
            Some((local, world))
        }
    }

    pub fn frame(&mut self) {
        let (lo, hi) = if self.scene.mode == ObjectMode::Edit {
            if let Some(bm) = self.scene.edit_mesh() {
                bm.bounds()
            } else {
                (v3(-1.0, -1.0, -1.0), v3(1.0, 1.0, 1.0))
            }
        } else if let Some(id) = self.scene.main.active_object_id() {
            if let Some(bm) = self.scene.main.eval_mesh(id) {
                let m = self.scene.main.object(id).map(|o| o.transform.matrix()).unwrap_or_default();
                let mut lo = v3(f32::MAX, f32::MAX, f32::MAX);
                let mut hi = v3(f32::MIN, f32::MIN, f32::MIN);
                for v in &bm.verts {
                    let p = m.point(v.co);
                    lo = v3(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
                    hi = v3(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
                }
                (lo, hi)
            } else {
                (v3(-1.0, -1.0, -1.0), v3(1.0, 1.0, 1.0))
            }
        } else {
            (v3(-2.0, -2.0, -2.0), v3(2.0, 2.0, 2.0))
        };
        if !lo.x.is_finite() || !hi.x.is_finite() {
            return;
        }
        let c = (lo + hi) * 0.5;
        let r = (hi - lo).len() * 0.5;
        self.camera.target = c;
        self.camera.distance = (r * 2.8).max(1.0);
        self.touch(false);
    }

    pub fn enter_edit(&mut self) {
        if let Some(id) = self.scene.main.active_object_id() {
            if self.scene.main.object(id).is_some_and(|o| o.kind == ObjectKind::Mesh) {
                self.scene.enter_edit(id);
                self.tool = Tool::Select;
                self.touch(false);
            }
        }
    }

    pub fn leave_edit(&mut self) {
        self.scene.leave_edit();
        self.touch(false);
    }

    pub fn set_reference(&mut self, ctx: &egui::Context, path: &Path) -> Result<(), String> {
        let img = image::open(path).map_err(|e| e.to_string())?;
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        if w == 0 || h == 0 {
            return Err("imagem vazia".into());
        }
        let tex = ctx.load_texture(
            format!("model-ref:{}", path.display()),
            egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw()),
            egui::TextureOptions::LINEAR,
        );
        self.reference = Some(Reference {
            name: path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "referência".into()),
            path: path.to_path_buf(),
            tex,
            w,
            h,
        });
        self.show_reference = true;
        self.status = format!("referência: {w} × {h}");
        Ok(())
    }

    pub fn use_texture(&mut self, path: &Path) {
        let Some(id) = self.active() else { return };
        let Some(obj) = self.scene.main.object_mut(id) else { return };
        let mut name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "textura".into());
        if name.is_empty() {
            name = "textura".into();
        }
        let mat_id = obj.materials.first().copied();
        let Some(mat_id) = mat_id else { return };
        if let Some(m) = self.scene.main.materials.iter_mut().find(|m| m.id == mat_id) {
            m.image = Some(path.to_string_lossy().into_owned());
            m.name = name;
        }
        self.status = format!("textura no material: {}", path.display());
        self.touch(false);
    }

    /// Turn a generated lace document into a mesh object, with one material
    /// per thread kind. This is the same herramienta the painting mode uses;
    /// here it lands as geometry.
    pub fn insert_lace(&mut self, doc: &LaceDoc, name: &str) {
        let model = doc.model();
        let mut slot_of: Vec<(LaceMaterial, u16)> = Vec::new();
        let mut face_mat: Vec<u16> = Vec::with_capacity(model.face_mat.len());
        for m in &model.face_mat {
            let slot = if let Some((_, s)) = slot_of.iter().find(|(k, _)| k == m) {
                *s
            } else {
                let s = slot_of.len() as u16;
                slot_of.push((*m, s));
                s
            };
            face_mat.push(slot);
        }
        let verts: Vec<V3> = model.mesh.verts.iter().map(|v| v3(v.x * 0.01, v.y * 0.01, v.z * 0.01)).collect();
        let faces: Vec<Vec<u32>> = model.mesh.faces.iter().map(|f| f.clone()).collect();
        let mut bm = BMesh::from_parts(verts, faces, Some(face_mat));
        bm.recalc_normals();
        self.scene.main.push_undo("inserir renda");
        let mut mats = Vec::new();
        for (m, _) in &slot_of {
            let c = lace::material_color(&model.spec, *m);
            mats.push(self.scene.main.add_material(m.label(), c));
        }
        if mats.is_empty() {
            mats.push(self.scene.main.default_material());
        }
        let id = self.scene.main.add_mesh_object_with_materials(name.to_string(), bm, mats);
        self.scene.main.select_only(id);
        self.scene.leave_edit();
        self.scene.mode = ObjectMode::Object;
        self.tool = Tool::Select;
        self.status = format!("renda: {} faces · {} fios", model.mesh.faces.len(), model.spec.style.label());
        self.frame();
    }

    /// Cria o pano dobrado e a malha de renda que o veste, usando a receita
    /// da aba renda. É a ferramenta "tecido" do modelador: o pano e os fios
    /// nascem juntos e alinhados, e o usuário pode continuar modelando.
    pub fn insert_cloth_with_lace(&mut self, doc: &LaceDoc, name: &str) {
        let verts: Vec<V3> = doc.cloth.verts.iter().map(|v| v3(v.x * 0.01, v.y * 0.01, v.z * 0.01)).collect();
        let faces: Vec<Vec<u32>> = doc.cloth.faces.iter().map(|f| f.to_vec()).collect();
        let mut bm = BMesh::from_parts(verts, faces, None);
        bm.recalc_normals();
        self.scene.main.push_undo("tecido com renda");
        let c = doc.spec.cloth_color;
        let mat = self.scene.main.add_material("tecido", [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0]);
        let cloth = self.scene.main.add_mesh_object_with_materials(format!("{name} · tecido"), bm, vec![mat]);
        let mut only = doc.spec.clone();
        only.show_cloth = false;
        let only = LaceDoc::build(&only);
        self.insert_lace(&only, name);
        self.scene.main.select_only(cloth);
        self.status = format!("tecido com renda · {} faces de pano · {}", only.model().mesh.faces.len(), doc.spec.fabric.label());
        self.frame();
    }

    pub fn add_primitive(&mut self, kind: Primitive) {
        let id = self.scene.main.add_primitive(kind, self.prim_size);
        self.scene.main.select_only(id);
        self.scene.leave_edit();
        self.status = format!("{}: {} faces", kind.label(), self.scene.main.object_mesh(id).map(|m| m.faces.len()).unwrap_or(0));
        self.touch(false);
    }

    pub fn add_from_obj(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let bm = BMesh::from_obj(&text)?;
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "objeto".into());
        self.scene.main.push_undo("importar OBJ");
        let id = self.scene.main.add_mesh_object(name, bm);
        self.scene.main.select_only(id);
        self.scene.leave_edit();
        self.touch(false);
        self.frame();
        Ok(())
    }

    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        io::save(&self.scene.main, path)?;
        self.name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "modelo".into());
        self.status = format!("salvo em {}", path.display());
        Ok(())
    }

    pub fn open(&mut self, path: &Path) -> Result<(), String> {
        io::load(&mut self.scene.main, path)?;
        self.name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "modelo".into());
        self.scene.leave_edit();
        self.scene.mode = ObjectMode::Object;
        self.scene.elem = Element::Face;
        self.touch(false);
        self.frame();
        self.status = format!("aberto {}", path.display());
        Ok(())
    }

    fn object_palette(&self, id: u32) -> Vec<[f32; 3]> {
        self.scene
            .main
            .object(id)
            .map(|o| {
                o.materials
                    .iter()
                    .map(|mid| self.scene.main.materials.iter().find(|m| m.id == *mid).map(|m| m.base_color).unwrap_or(o.color))
                    .collect()
            })
            .unwrap_or_else(|| vec![[0.64, 0.68, 0.74]])
    }

    fn build_views(&self) -> Vec<MeshView> {
        let mut views = Vec::new();
        let edit = self.scene.mode == ObjectMode::Edit;
        let edit_id = self.scene.edit_object;
        for o in &self.scene.main.objects {
            if !o.visible || o.kind != ObjectKind::Mesh {
                continue;
            }
            let is_edit = edit && edit_id == Some(o.id);
            let Some(bm) = (if is_edit { self.scene.main.object_mesh(o.id).cloned() } else { self.scene.main.eval_mesh(o.id) }) else { continue };
            let palette = self.object_palette(o.id);
            let selected: HashSet<usize> = if is_edit { bm.faces.iter().enumerate().filter(|(_, f)| f.sel).map(|(i, _)| i).collect() } else { HashSet::new() };
            let mut v = MeshView::from_bmesh(&bm, &palette, &selected, [0.96, 0.62, 0.18], o.transform.matrix());
            v.selected = !is_edit && o.selected;
            v.wire = is_edit || self.wire || (!is_edit && o.selected);
            views.push(v);
        }
        views
    }

    fn render_viewport(&self, w: u32, h: u32) -> Vec<u8> {
        let views = self.build_views();
        let opts = Options {
            background: [0.0, 0.0, 0.0, 0.0],
            grid: self.show_grid,
            axes: self.show_axes,
            wireframe: self.wire,
            dim_unselected: self.scene.mode == ObjectMode::Edit,
            dark: self.dark,
        };
        render::render(&views, &self.camera, w, h, &opts)
    }

    fn view_key(&self, w: u32, h: u32) -> u64 {
        let mut s = std::collections::hash_map::DefaultHasher::new();
        self.scene.main.revision.hash(&mut s);
        self.selection_rev.hash(&mut s);
        self.camera.yaw.to_bits().hash(&mut s);
        self.camera.pitch.to_bits().hash(&mut s);
        self.camera.distance.to_bits().hash(&mut s);
        self.camera.fov.to_bits().hash(&mut s);
        self.camera.target.x.to_bits().hash(&mut s);
        self.camera.target.y.to_bits().hash(&mut s);
        self.camera.target.z.to_bits().hash(&mut s);
        self.camera.ortho.hash(&mut s);
        self.wire.hash(&mut s);
        self.show_grid.hash(&mut s);
        self.show_axes.hash(&mut s);
        (w, h, self.scene.mode as u8, self.scene.elem as u8).hash(&mut s);
        s.finish()
    }

    // ── picking and maths ───────────────────────────────────────────────

    fn world_on_plane(&self, pos: egui::Pos2, rect: egui::Rect, center: V3) -> V3 {
        let (o, d) = self.camera.ray(pos.x - rect.left(), pos.y - rect.top(), rect.width(), rect.height());
        let n = (self.camera.target - self.camera.eye()).norm();
        let denom = d.dot(n);
        if denom.abs() < 1e-6 {
            return center;
        }
        let t = (center - o).dot(n) / denom;
        o + d * t
    }

    fn axis_vec(i: usize) -> V3 {
        match i {
            0 => v3(1.0, 0.0, 0.0),
            1 => v3(0.0, 1.0, 0.0),
            _ => v3(0.0, 0.0, 1.0),
        }
    }

    fn pick_object(&self, pos: egui::Pos2, rect: egui::Rect) -> Option<(u32, usize)> {
        let (o, d) = self.camera.ray(pos.x - rect.left(), pos.y - rect.top(), rect.width(), rect.height());
        let mut best: Option<(f32, u32, usize)> = None;
        for obj in &self.scene.main.objects {
            if !obj.visible || obj.kind != ObjectKind::Mesh {
                continue;
            }
            let Some(bm) = self.scene.main.eval_mesh(obj.id) else { continue };
            let inv = obj.transform.matrix().inverse();
            let lo = inv.point(o);
            let ld = inv.dir(d).norm();
            for (fi, f) in bm.faces.iter().enumerate() {
                if f.verts.len() < 3 {
                    continue;
                }
                let a = bm.verts[f.verts[0] as usize].co;
                for k in 1..f.verts.len() - 1 {
                    let b = bm.verts[f.verts[k] as usize].co;
                    let c = bm.verts[f.verts[k + 1] as usize].co;
                    if let Some(t) = render::ray_triangle(lo, ld, a, b, c) {
                        if best.is_none_or(|(bt, _, _)| t < bt) {
                            best = Some((t, obj.id, fi));
                        }
                    }
                }
            }
        }
        best.map(|(_, id, fi)| (id, fi))
    }

    fn pick_edit(&self, pos: egui::Pos2, rect: egui::Rect) -> Option<(Element, u32, usize)> {
        let id = self.scene.edit_object?;
        let obj = self.scene.main.object(id)?;
        let bm = self.scene.main.object_mesh(id)?;
        let world = obj.transform.matrix();
        let proj = |p: V3| self.camera.project(world.point(p), rect.width(), rect.height()).map(|q| egui::pos2(rect.left() + q[0], rect.top() + q[1]));
        let elem = self.elem();
        if elem == Element::Vertex {
            let mut best: Option<(f32, u32)> = None;
            for (i, v) in bm.verts.iter().enumerate() {
                if let Some(q) = proj(v.co) {
                    let dd = q.distance(pos);
                    if dd < 10.0 && best.is_none_or(|(bd, _)| dd < bd) {
                        best = Some((dd, i as u32));
                    }
                }
            }
            if let Some((_, i)) = best {
                return Some((Element::Vertex, id, i as usize));
            }
        }
        if elem == Element::Edge {
            let mut best: Option<(f32, usize)> = None;
            for (i, e) in bm.edges.iter().enumerate() {
                if let (Some(a), Some(b)) = (proj(bm.verts[e.a as usize].co), proj(bm.verts[e.b as usize].co)) {
                    let dd = dist_to_segment(pos, a, b);
                    if dd < 8.0 && best.is_none_or(|(bd, _)| dd < bd) {
                        best = Some((dd, i));
                    }
                }
            }
            if let Some((_, i)) = best {
                return Some((Element::Edge, id, i));
            }
        }
        // face by ray
        let (o, d) = self.camera.ray(pos.x - rect.left(), pos.y - rect.top(), rect.width(), rect.height());
        let inv = world.inverse();
        let lo = inv.point(o);
        let ld = inv.dir(d).norm();
        let mut best: Option<(f32, usize)> = None;
        for (fi, f) in bm.faces.iter().enumerate() {
            if f.verts.len() < 3 {
                continue;
            }
            let a = bm.verts[f.verts[0] as usize].co;
            for k in 1..f.verts.len() - 1 {
                let b = bm.verts[f.verts[k] as usize].co;
                let c = bm.verts[f.verts[k + 1] as usize].co;
                if let Some(t) = render::ray_triangle(lo, ld, a, b, c) {
                    if best.is_none_or(|(bt, _)| t < bt) {
                        best = Some((t, fi));
                    }
                }
            }
        }
        best.map(|(_, fi)| (Element::Face, id, fi))
    }

    fn select_at(&mut self, pos: egui::Pos2, rect: egui::Rect, additive: bool) {
        if self.scene.mode == ObjectMode::Edit {
            let pick = self.pick_edit(pos, rect);
            if let Some(bm) = self.scene.edit_mesh_mut() {
                if !additive {
                    bm.clear_selection();
                }
                match pick {
                    Some((Element::Vertex, _, i)) => {
                        if let Some(v) = bm.verts.get_mut(i) {
                            v.sel = if additive { !v.sel } else { true };
                        }
                    }
                    Some((Element::Edge, _, i)) => {
                        if let Some(e) = bm.edges.get_mut(i) {
                            e.sel = if additive { !e.sel } else { true };
                        }
                    }
                    Some((Element::Face, _, i)) => {
                        if let Some(f) = bm.faces.get_mut(i) {
                            f.sel = if additive { !f.sel } else { true };
                        }
                    }
                    _ => {}
                }
            }
        } else if let Some((id, _)) = self.pick_object(pos, rect) {
            if additive {
                self.scene.main.toggle_select(id);
            } else {
                self.scene.main.select_only(id);
            }
        } else if !additive {
            for o in &mut self.scene.main.objects {
                o.selected = false;
            }
            self.scene.main.revision += 1;
        }
        self.touch_select();
    }

    fn start_transform(&mut self, tool: Tool, start: egui::Pos2, axis: Option<usize>, rect: egui::Rect) {
        let Some((local, world)) = self.selection_center() else { return };
        if self.scene.mode == ObjectMode::Edit {
            let Some(bm) = self.scene.edit_mesh() else { return };
            let verts = bm.selected_vertices_for(self.elem());
            if verts.is_empty() {
                return;
            }
            let orig: Vec<(u32, V3)> = verts.iter().map(|v| (*v, bm.verts[*v as usize].co)).collect();
            let id = self.scene.edit_object.unwrap_or(0);
            self.scene.main.push_undo(tool.label());
            self.drag = Some(Drag {
                kind: DragKind::Transform {
                    object: false,
                    elem: self.elem(),
                    mode: tool,
                    orig_verts: orig,
                    orig_objs: Vec::new(),
                    center: local,
                },
                start,
                axis,
                value: 0.0,
            });
            let _ = (world, rect, id);
        } else {
            let ids = self.scene.main.selected_objects();
            if ids.is_empty() {
                return;
            }
            let orig: Vec<(u32, techne_core::model::Transform)> = ids.iter().filter_map(|id| self.scene.main.object(*id).map(|o| (*id, o.transform.clone()))).collect();
            self.scene.main.push_undo(tool.label());
            self.drag = Some(Drag {
                kind: DragKind::Transform { object: true, elem: Element::Face, mode: tool, orig_verts: Vec::new(), orig_objs: orig, center: world },
                start,
                axis,
                value: 0.0,
            });
        }
        // rect is part of the signature so the caller reads naturally; the
        // actual plane maths happens on each update
        let _ = rect;
    }

    fn update_drag(&mut self, pos: egui::Pos2, rect: egui::Rect) {
        let Some(mut drag) = self.drag.take() else { return };
        let dx = pos.x - drag.start.x;
        let dy = pos.y - drag.start.y;
        let scale = 2.0 * self.camera.distance * (self.camera.fov.to_radians() * 0.5).tan() / rect.height().max(1.0);
        match &mut drag.kind {
            DragKind::Transform { object, elem, mode, orig_verts, orig_objs, center } => {
                match mode {
                    Tool::Move => {
                        let a = self.world_on_plane(drag.start, rect, *center);
                        let b = self.world_on_plane(pos, rect, *center);
                        let mut delta = b - a;
                        if let Some(ax) = drag.axis {
                            let av = Self::axis_vec(ax);
                            delta = av * delta.dot(av);
                        }
                        if self.snap {
                            delta = v3((delta.x * 10.0).round() / 10.0, (delta.y * 10.0).round() / 10.0, (delta.z * 10.0).round() / 10.0);
                        }
                        drag.value = delta.len();
                        if *object {
                            for (id, orig) in orig_objs.iter() {
                                if let Some(o) = self.scene.main.object_mut(*id) {
                                    o.transform.location = orig.location + delta;
                                }
                            }
                            self.scene.main.touch_transform();
                        } else {
                            let inv = self
                                .scene
                                .edit_object
                                .and_then(|id| self.scene.main.object(id))
                                .map(|o| o.transform.matrix().inverse());
                            let local = inv.map(|m| m.dir(delta)).unwrap_or(delta);
                            if let Some(bm) = self.scene.edit_mesh_mut() {
                                for (v, p) in orig_verts.iter() {
                                    if let Some(v) = bm.verts.get_mut(*v as usize) {
                                        v.co = *p + local;
                                    }
                                }
                                self.scene.main.touch_geometry();
                            }
                        }
                    }
                    Tool::Rotate => {
                        let axis = drag.axis.unwrap_or(2);
                        let angle = if drag.axis.is_some() { dx * 0.01 } else { (dx + dy) * 0.006 };
                        drag.value = angle.to_degrees();
                        let av = Self::axis_vec(axis);
                        if *object {
                            for (id, orig) in orig_objs.iter() {
                                if let Some(o) = self.scene.main.object_mut(*id) {
                                    o.transform = orig.clone();
                                    let deg = angle.to_degrees();
                                    match axis {
                                        0 => o.transform.rotation.x += deg,
                                        1 => o.transform.rotation.y += deg,
                                        _ => o.transform.rotation.z += deg,
                                    }
                                }
                            }
                            self.scene.main.touch_transform();
                        } else {
                            let inv = self
                                .scene
                                .edit_object
                                .and_then(|id| self.scene.main.object(id))
                                .map(|o| o.transform.matrix().inverse());
                            let local_axis = inv.map(|m| m.dir(av).norm()).unwrap_or(av);
                            if let Some(bm) = self.scene.edit_mesh_mut() {
                                for (v, p) in orig_verts.iter() {
                                    if let Some(v) = bm.verts.get_mut(*v as usize) {
                                        v.co = *p;
                                    }
                                }
                                bm.rotate_sel(*center, local_axis, angle, *elem);
                                self.scene.main.touch_geometry();
                            }
                        }
                    }
                    Tool::Scale => {
                        let f = (1.0 + (dx - dy) / 160.0).clamp(0.02, 20.0);
                        drag.value = f;
                        if *object {
                            for (id, orig) in orig_objs.iter() {
                                if let Some(o) = self.scene.main.object_mut(*id) {
                                    o.transform = orig.clone();
                                    o.transform.scale = match drag.axis {
                                        Some(0) => v3(orig.scale.x * f, orig.scale.y, orig.scale.z),
                                        Some(1) => v3(orig.scale.x, orig.scale.y * f, orig.scale.z),
                                        Some(2) => v3(orig.scale.x, orig.scale.y, orig.scale.z * f),
                                        _ => orig.scale * f,
                                    };
                                }
                            }
                            self.scene.main.touch_transform();
                        } else if let Some(bm) = self.scene.edit_mesh_mut() {
                            for (v, p) in orig_verts.iter() {
                                if let Some(v) = bm.verts.get_mut(*v as usize) {
                                    v.co = *p;
                                }
                            }
                            bm.scale_sel(*center, f, *elem);
                            self.scene.main.touch_geometry();
                        }
                    }
                    _ => {}
                }
                self.selection_rev += 1;
                self.view_tex = None;
            }
            DragKind::Extrude { obj, orig } => {
                let offset = (drag.start.y - pos.y) * scale * if self.snap { 0.1 } else { 1.0 };
                drag.value = offset;
                let mut bm = orig.clone();
                bm.extrude_region(offset);
                let mesh_id = self.scene.main.object(*obj).and_then(|o| o.mesh);
                if let Some(mid) = mesh_id {
                    if let Some(m) = self.scene.main.mesh_mut(mid) {
                        m.bm = bm;
                    }
                }
                self.scene.main.touch_geometry();
                self.selection_rev += 1;
                self.view_tex = None;
            }
            DragKind::Inset { obj, orig } => {
                let amount = (pos.x - drag.start.x) * scale;
                let depth = (drag.start.y - pos.y) * scale;
                drag.value = amount;
                let mut bm = orig.clone();
                bm.inset_selected_faces(amount.max(0.0), depth * 0.15);
                let mesh_id = self.scene.main.object(*obj).and_then(|o| o.mesh);
                if let Some(mid) = mesh_id {
                    if let Some(m) = self.scene.main.mesh_mut(mid) {
                        m.bm = bm;
                    }
                }
                self.scene.main.touch_geometry();
                self.selection_rev += 1;
                self.view_tex = None;
            }
        }
        self.drag = Some(drag);
        ui_repaint();
    }

    fn start_extrude(&mut self, start: egui::Pos2, rect: egui::Rect) {
        let Some(id) = self.scene.edit_object else { return };
        let Some(orig) = self.scene.edit_mesh().cloned() else { return };
        if orig.selected_faces().is_empty() {
            self.status = "selecione uma face para extrudar".into();
            return;
        }
        self.scene.main.push_undo("extrudar");
        self.drag = Some(Drag { kind: DragKind::Extrude { obj: id, orig }, start, axis: None, value: 0.0 });
        let _ = rect;
    }

    fn start_inset(&mut self, start: egui::Pos2, rect: egui::Rect) {
        let Some(id) = self.scene.edit_object else { return };
        let Some(orig) = self.scene.edit_mesh().cloned() else { return };
        if orig.selected_faces().is_empty() {
            self.status = "selecione uma face para o inset".into();
            return;
        }
        self.scene.main.push_undo("inset");
        self.drag = Some(Drag { kind: DragKind::Inset { obj: id, orig }, start, axis: None, value: 0.0 });
        let _ = rect;
    }

    fn finish_drag(&mut self) {
        if let Some(d) = self.drag.take() {
            match &d.kind {
                DragKind::Transform { mode, .. } => self.status = format!("{}: {:.2}", mode.label(), d.value),
                DragKind::Extrude { .. } => self.status = format!("extrusão: {:.2}", d.value),
                DragKind::Inset { .. } => self.status = format!("inset: {:.2}", d.value),
            }
            self.touch(false);
        }
    }

    fn shortcut(&mut self, ui: &egui::Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let k = |key| ui.input(|i| i.key_pressed(key) && i.modifiers.is_none());
        let cmd = |key| ui.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, key)));
        if ui.input_mut(|i| i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z))) {
            self.scene.main.redo();
            self.touch(true);
        } else if cmd(egui::Key::Z) {
            self.scene.main.undo();
            self.touch(true);
        }
        if k(egui::Key::Tab) {
            if self.scene.mode == ObjectMode::Object {
                self.enter_edit();
            } else {
                self.leave_edit();
            }
        }
        if self.scene.mode == ObjectMode::Edit {
            if k(egui::Key::Num1) {
                self.scene.elem = Element::Vertex;
                self.touch_select();
            }
            if k(egui::Key::Num2) {
                self.scene.elem = Element::Edge;
                self.touch_select();
            }
            if k(egui::Key::Num3) {
                self.scene.elem = Element::Face;
                self.touch_select();
            }
            if k(egui::Key::E) {
                self.tool = Tool::Extrude;
            }
            if k(egui::Key::I) {
                self.tool = Tool::Inset;
            }
            if k(egui::Key::A) {
                if let Some(bm) = self.scene.edit_mesh_mut() {
                    bm.select_all(true);
                }
                self.touch_select();
            }
            if k(egui::Key::X) || k(egui::Key::Delete) {
                self.delete_selected();
            }
            if k(egui::Key::M) {
                self.merge_selected();
            }
            if k(egui::Key::F) {
                self.fill_selected();
            }
        } else {
            if k(egui::Key::G) {
                self.tool = Tool::Move;
            }
            if k(egui::Key::R) {
                self.tool = Tool::Rotate;
            }
            if k(egui::Key::S) {
                self.tool = Tool::Scale;
            }
            if k(egui::Key::X) || k(egui::Key::Delete) {
                self.delete_objects();
            }
            if k(egui::Key::A) {
                for o in &mut self.scene.main.objects {
                    o.selected = true;
                }
                self.scene.main.revision += 1;
                self.touch_select();
            }
        }
        if k(egui::Key::Home) || k(egui::Key::Num0) {
            self.frame();
        }
    }

    fn delete_selected(&mut self) {
        if self.scene.mode != ObjectMode::Edit {
            self.delete_objects();
            return;
        }
        self.scene.main.push_undo("excluir");
        let elem = self.elem();
        if let Some(bm) = self.scene.edit_mesh_mut() {
            bm.delete_selected(elem);
        }
        self.scene.main.touch_geometry();
        self.touch_select();
        self.status = "excluído".into();
    }

    fn delete_objects(&mut self) {
        let ids = self.scene.main.selected_objects();
        if ids.is_empty() {
            return;
        }
        for id in ids {
            self.scene.main.delete_object(id);
        }
        self.touch(false);
        self.status = "objeto excluído".into();
    }

    fn merge_selected(&mut self) {
        if self.scene.mode != ObjectMode::Edit {
            return;
        }
        self.scene.main.push_undo("juntar vértices");
        if let Some(bm) = self.scene.edit_mesh_mut() {
            bm.merge_selected_verts();
            self.scene.main.touch_geometry();
            self.touch_select();
            self.status = "vértices juntados".into();
        }
    }

    fn fill_selected(&mut self) {
        if self.scene.mode != ObjectMode::Edit {
            return;
        }
        self.scene.main.push_undo("preencher");
        let ok = if let Some(bm) = self.scene.edit_mesh_mut() {
            let ok = bm.fill_selected_edges();
            self.scene.main.touch_geometry();
            self.touch_select();
            ok
        } else {
            false
        };
        self.status = if ok { "face criada".into() } else { "selecione um anel de arestas fechado".into() };
    }

    fn gizmo(&self, rect: egui::Rect) -> Option<(V3, egui::Pos2, [Option<egui::Pos2>; 3])> {
        let (_, center) = self.selection_center()?;
        let c = self.camera.project(center, rect.width(), rect.height())?;
        let cpos = egui::pos2(rect.left() + c[0], rect.top() + c[1]);
        let len = (self.camera.distance * 0.12).max(0.2);
        let mut ends = [None, None, None];
        for (i, e) in ends.iter_mut().enumerate() {
            let p = center + Self::axis_vec(i) * len;
            if let Some(q) = self.camera.project(p, rect.width(), rect.height()) {
                *e = Some(egui::pos2(rect.left() + q[0], rect.top() + q[1]));
            }
        }
        Some((center, cpos, ends))
    }

    fn gizmo_axis(&self, pos: egui::Pos2, rect: egui::Rect) -> Option<usize> {
        let (_, c, ends) = self.gizmo(rect)?;
        let mut best: Option<(f32, usize)> = None;
        for (i, e) in ends.iter().enumerate() {
            if let Some(e) = e {
                let d = dist_to_segment(pos, c, *e);
                if d < 7.0 && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, i));
                }
            }
        }
        best.map(|(_, i)| i)
    }
}

fn dist_to_segment(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let ab = b - a;
    let ap = p - a;
    let l2 = ab.length_sq();
    if l2 <= 1e-6 {
        return p.distance(a);
    }
    let t = (ap.dot(ab) / l2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

thread_local! {
    static REPAINT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn ui_repaint() {
    REPAINT.with(|r| r.set(true));
}

impl App {
    pub(crate) fn model_ui(&mut self, st: &mut Studio, ui: &mut egui::Ui) {
        let p = self.palette;
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else { return };
        st.model.dark = p.dark;
        st.model.shortcut(ui);
        // ── header ───────────────────────────────────────────────────────
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(2.0);
            let modes = [("", "objeto"), ("", "editar")];
            let sel = if st.model.scene.mode == ObjectMode::Edit { 1 } else { 0 };
            if let Some(i) = kit::segmented(ui, &modes, sel, p) {
                if i == 1 && sel == 0 {
                    st.model.enter_edit();
                } else if i == 0 && sel == 1 {
                    st.model.leave_edit();
                }
            }
            if st.model.scene.mode == ObjectMode::Edit {
                ui.add_space(2.0);
                let elems = [("", "vértice"), ("", "aresta"), ("", "face")];
                let es = match st.model.scene.elem {
                    Element::Vertex => 0,
                    Element::Edge => 1,
                    Element::Face => 2,
                };
                if let Some(i) = kit::segmented(ui, &elems, es, p) {
                    let e = [Element::Vertex, Element::Edge, Element::Face][i];
                    if e != st.model.scene.elem {
                        if let Some(bm) = st.model.scene.edit_mesh_mut() {
                            bm.promote_selection(e);
                        }
                        st.model.scene.elem = e;
                        st.model.touch_select();
                    }
                }
            }
            ui.separator();
            crate::studios::chrome::menu(ui, "adicionar", p, |ui| {
                for k in Primitive::ALL {
                    if kit::menu_item(ui, icons::SHAPES, k.label(), p) {
                        st.model.add_primitive(k);
                        ui.close();
                    }
                }
                kit::menu_sep(ui, p);
                if kit::menu_item(ui, icons::PLUS, "vazio", p) {
                    let id = st.model.scene.main.add_empty("vazio", v3(0.0, 0.0, 0.0));
                    st.model.scene.main.select_only(id);
                    st.model.touch(false);
                    ui.close();
                }
                if kit::menu_item(ui, icons::UPLOAD, "importar OBJ…", p) {
                    if let Some(f) = rfd::FileDialog::new().add_filter("Wavefront OBJ", &["obj"]).set_directory(&self.vault.as_ref().map(|v| v.root.clone()).unwrap_or(root.clone())).pick_file() {
                        match st.model.add_from_obj(&f) {
                            Ok(()) => st.toast = Some(format!("OBJ importado: {}", f.display())),
                            Err(e) => st.model.error = Some(e),
                        }
                    }
                    ui.close();
                }
                if kit::menu_item(ui, icons::SHAPES, &format!("malha de renda ({:.0} mm)", st.lace.spec.width_mm), p) {
                    st.lace.ensure();
                    if let Some(doc) = st.lace.doc.as_ref() {
                        let name = format!("renda {}", st.lace.spec.style.label().to_lowercase());
                        let doc = doc.clone();
                        st.model.insert_lace(&doc, &name);
                    }
                    ui.close();
                }
                if kit::menu_item(ui, icons::FEATHER, "tecido com renda", p) {
                    st.lace.ensure();
                    if let Some(doc) = st.lace.doc.as_ref() {
                        let doc = doc.clone();
                        st.model.insert_cloth_with_lace(&doc, "tecido");
                    }
                    ui.close();
                }
            });
            // ── ferramenta tecido (3D) ───────────────────────────────
            let cloth_toggle = ui.make_persistent_id("model-cloth-tool");
            let r = kit::button(ui, Some(icons::FEATHER), "tecido", p).on_hover_text("Ferramenta tecido: pano dobrado + renda");
            if r.clicked() {
                egui::Popup::toggle_id(ui.ctx(), cloth_toggle);
            }
            egui::Popup::from_toggle_button_response(&r)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_min_width(258.0);
                    ui.label(RichText::new("tecido com renda").font(kit::medium(12.0)).color(p.text));
                    ui.add_space(4.0);
                    let mut style = st.lace.spec.style;
                    egui::ComboBox::from_id_salt("model-cloth-style")
                        .width(150.0)
                        .selected_text(style.label())
                        .show_ui(ui, |ui| {
                            for s in Style::ALL {
                                ui.selectable_value(&mut style, s, s.label());
                            }
                        });
                    if style != st.lace.spec.style {
                        st.lace.spec.set_style(style);
                    }
                    let mut fabric = st.lace.spec.fabric;
                    egui::ComboBox::from_id_salt("model-cloth-fabric")
                        .width(150.0)
                        .selected_text(fabric.label())
                        .show_ui(ui, |ui| {
                            for f in Fabric::ALL {
                                ui.selectable_value(&mut fabric, f, f.label());
                            }
                        });
                    if fabric != st.lace.spec.fabric {
                        st.lace.spec.fabric = fabric;
                        st.lace.spec.apply_fabric_drape();
                    }
                    ui.add(egui::Slider::new(&mut st.lace.spec.fold_amp_mm, 0.0..=55.0).text("dobra mm"));
                    ui.add(egui::Slider::new(&mut st.lace.spec.fold_freq, 0.3..=6.0).text("frequência"));
                    ui.add_space(4.0);
                    if kit::primary(ui, "criar pano com renda", p).clicked() {
                        st.lace.ensure();
                        if let Some(doc) = st.lace.doc.as_ref() {
                            let doc = doc.clone();
                            st.model.insert_cloth_with_lace(&doc, "tecido");
                        }
                        ui.close();
                    }
                    ui.label(RichText::new("A receita é a mesma da aba renda; o pano e os fios nascem alinhados e continuam editáveis.").size(9.5).color(p.faint));
                });
            crate::studios::chrome::menu(ui, "malha", p, |ui| {
                if kit::menu_item(ui, icons::GRID_2X2, "subdividir faces", p) {
                    st.model.subdivide();
                    ui.close();
                }
                if kit::menu_item(ui, icons::COPY, "duplicar objeto", p) {
                    if let Some(id) = st.model.scene.main.active_object_id() {
                        if let Some(new) = st.model.scene.main.duplicate_object(id) {
                            st.model.scene.main.select_only(new);
                        }
                    }
                    st.model.touch(false);
                    ui.close();
                }
                if kit::menu_item(ui, icons::MOVE, "juntar vértices", p) {
                    st.model.merge_selected();
                    ui.close();
                }
                if kit::menu_item(ui, icons::SQUARE, "preencher arestas", p) {
                    st.model.fill_selected();
                    ui.close();
                }
                if kit::menu_item(ui, icons::REFRESH_CW, "recalcular normais", p) {
                    if st.model.scene.mode == ObjectMode::Edit {
                        st.model.scene.main.push_undo("recalcular normais");
                        if let Some(bm) = st.model.scene.edit_mesh_mut() {
                            bm.recalc_normals();
                            st.model.scene.main.touch_geometry();
                        }
                        st.model.touch(false);
                    }
                    ui.close();
                }
                if kit::menu_item(ui, icons::SPLIT, "inverter normais", p) {
                    if st.model.scene.mode == ObjectMode::Edit {
                        st.model.scene.main.push_undo("inverter normais");
                        if let Some(bm) = st.model.scene.edit_mesh_mut() {
                            if bm.selected_faces().is_empty() {
                                bm.flip_all();
                            } else {
                                bm.flip_selected_faces();
                            }
                            st.model.scene.main.touch_geometry();
                        }
                        st.model.touch(false);
                    }
                    ui.close();
                }
            });
            crate::studios::chrome::menu(ui, "arquivo", p, |ui| {
                if kit::menu_item(ui, icons::FILE_PLUS, "novo modelo", p) {
                    st.model.scene = Scene::default();
                    st.model.scene.main.add_primitive(Primitive::Cube, 2.0);
                    st.model.frame();
                    st.model.touch(false);
                    ui.close();
                }
                if kit::menu_item(ui, icons::FOLDER_OPEN, "abrir .tmodel…", p) {
                    if let Some(f) = rfd::FileDialog::new().add_filter("techne model", &["tmodel"]).set_directory(&root).pick_file() {
                        match st.model.open(&f) {
                            Ok(()) => {
                                st.model.rel = f.strip_prefix(&root).ok().map(|p| p.to_string_lossy().replace('\\', "/"));
                                st.toast = Some(format!("modelo aberto: {}", f.display()));
                            }
                            Err(e) => st.model.error = Some(e),
                        }
                    }
                    ui.close();
                }
                if kit::menu_item(ui, icons::SAVE, "salvar .tmodel…", p) {
                    if let Some(f) = rfd::FileDialog::new().add_filter("techne model", &["tmodel"]).set_directory(&root.join("Modelos")).set_file_name(format!("{}.tmodel", st.model.name)).save_file() {
                        match st.model.save(&f) {
                            Ok(()) => {
                                st.model.rel = f.strip_prefix(&root).ok().map(|p| p.to_string_lossy().replace('\\', "/"));
                                st.toast = Some(format!("modelo salvo: {}", f.display()));
                            }
                            Err(e) => st.model.error = Some(e),
                        }
                    }
                    ui.close();
                }
                kit::menu_sep(ui, p);
                if kit::menu_item(ui, icons::DOWNLOAD, "exportar OBJ…", p) {
                    if let Some(f) = rfd::FileDialog::new().add_filter("Wavefront OBJ", &["obj"]).set_directory(&root.join("Modelos")).set_file_name(format!("{}.obj", st.model.name)).save_file() {
                        match io::export_obj(&st.model.scene.main, &f) {
                            Ok(()) => st.toast = Some(format!("OBJ salvo: {}", f.display())),
                            Err(e) => st.model.error = Some(e),
                        }
                    }
                    ui.close();
                }
                if kit::menu_item(ui, icons::DOWNLOAD, "exportar STL…", p) {
                    if let Some(f) = rfd::FileDialog::new().add_filter("STL", &["stl"]).set_directory(&root.join("Modelos")).set_file_name(format!("{}.stl", st.model.name)).save_file() {
                        match io::export_stl(&st.model.scene.main, &f, false) {
                            Ok(()) => st.toast = Some(format!("STL salvo: {}", f.display())),
                            Err(e) => st.model.error = Some(e),
                        }
                    }
                    ui.close();
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(2.0);
                if kit::icon_button(ui, icons::UNDO_2, "Desfazer (Cmd+Z)", false, p).clicked() {
                    st.model.scene.main.undo();
                    st.model.touch(true);
                }
                if kit::icon_button(ui, icons::REDO_2, "Refazer", false, p).clicked() {
                    st.model.scene.main.redo();
                    st.model.touch(true);
                }
                ui.separator();
                if kit::chip(ui, None, "grade", st.model.show_grid, p).clicked() {
                    st.model.show_grid = !st.model.show_grid;
                    st.model.touch(false);
                }
                if kit::chip(ui, None, "fios", st.model.wire, p).clicked() {
                    st.model.wire = !st.model.wire;
                    st.model.touch(false);
                }
                if kit::chip(ui, None, "snap", st.model.snap, p).clicked() {
                    st.model.snap = !st.model.snap;
                }
                if kit::chip(ui, None, if st.model.camera.ortho { "orto" } else { "persp" }, st.model.camera.ortho, p).clicked() {
                    st.model.camera.ortho = !st.model.camera.ortho;
                    st.model.touch(false);
                }
            });
        });
        crate::kit::hairline(ui, p);
        // ── body ─────────────────────────────────────────────────────────
        let full = ui.available_rect_before_wrap();
        let rail_w = 46.0;
        let right_w = 300.0;
        let body_bottom = full.max.y - 22.0;
        let left = egui::Rect::from_min_max(full.min, egui::pos2(full.min.x + rail_w, body_bottom));
        let right = egui::Rect::from_min_max(egui::pos2(full.max.x - right_w, full.min.y), egui::pos2(full.max.x, body_bottom));
        let center = egui::Rect::from_min_max(egui::pos2(left.max.x, full.min.y + 4.0), egui::pos2(right.min.x - 2.0, body_bottom));
        ui.painter().vline(left.max.x + 0.5, left.y_range(), egui::Stroke::new(1.0_f32, p.border));
        ui.painter().vline(right.min.x - 0.5, right.y_range(), egui::Stroke::new(1.0_f32, p.border));
        // tool rail
        ui.scope_builder(egui::UiBuilder::new().max_rect(left.shrink2(egui::vec2(3.0, 6.0))), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(2.0);
                for t in Tool::ALL {
                    let sel = st.model.tool == t;
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(36.0, 34.0), Sense::click());
                    if sel {
                        ui.painter().rect_filled(r, 8.0, p.bg_hover);
                        ui.painter().rect_stroke(r, 8.0, egui::Stroke::new(1.0_f32, p.border_strong), egui::StrokeKind::Inside);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 8.0, p.bg_secondary);
                    }
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, t.glyph(), kit::icon_font(16.0), if sel { p.text } else { p.muted });
                    if resp.on_hover_text(t.tip()).clicked() {
                        st.model.tool = t;
                    }
                }
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);
                if kit::icon_button(ui, icons::PLUS, "Adicionar (A)", false, p).clicked() {
                    let id = st.model.scene.main.add_primitive(Primitive::Cube, st.model.prim_size);
                    st.model.scene.main.select_only(id);
                    st.model.touch(false);
                }
                if kit::icon_button(ui, icons::TRASH_2, "Excluir (X)", false, p).clicked() {
                    st.model.delete_selected();
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.add_space(4.0);
                    if kit::icon_button(ui, icons::CIRCLE_HELP, "Atalhos", false, p).clicked() {
                        st.model.help = !st.model.help;
                    }
                    if kit::icon_button(ui, icons::FOCUS, "Enquadrar (Home)", false, p).clicked() {
                        st.model.frame();
                    }
                });
            });
        });
        // right panels
        ui.scope_builder(egui::UiBuilder::new().max_rect(right.shrink2(egui::vec2(8.0, 6.0))), |ui| {
            self.model_panels(st, ui, p);
        });
        // viewport
        let view = ui.interact(center, egui::Id::new("model-viewport"), Sense::click_and_drag());
        ui.scope_builder(egui::UiBuilder::new().max_rect(center), |ui| {
            self.model_viewport(st, ui, center, &view, p);
        });
        // status bar
        let status = egui::Rect::from_min_max(egui::pos2(full.min.x, full.max.y - 20.0), full.max);
        ui.painter().rect_filled(status, 0.0, p.bg_secondary);
        ui.painter().hline(status.x_range(), status.top(), egui::Stroke::new(1.0_f32, p.border));
        ui.scope_builder(egui::UiBuilder::new().max_rect(status.shrink2(egui::vec2(8.0, 2.0))), |ui| {
            ui.horizontal(|ui| {
                let mode_label = if st.model.scene.mode == ObjectMode::Edit {
                    format!("editar · {}", st.model.scene.elem.label())
                } else {
                    "objeto".to_string()
                };
                ui.label(RichText::new(mode_label).size(10.5).color(p.faint));
                if let Some(id) = st.model.active() {
                    if let Some(obj) = st.model.scene.main.object(id) {
                        ui.label(RichText::new(format!("· {}", obj.name)).size(10.5).color(p.muted));
                    }
                }
                let (v, e, f) = st
                    .model
                    .scene
                    .edit_mesh()
                    .or_else(|| st.model.scene.main.active_object_id().and_then(|id| st.model.scene.main.object_mesh(id)))
                    .map(|bm| (bm.verts.len(), bm.edges.len(), bm.faces.len()))
                    .unwrap_or((0, 0, 0));
                ui.label(RichText::new(format!("· {v} vértices · {e} arestas · {f} faces")).size(10.5).color(p.faint));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !st.model.status.is_empty() {
                        ui.label(RichText::new(&st.model.status).size(10.5).color(p.muted));
                    }
                    if st.model.scene.main.can_undo() {
                        ui.label(RichText::new(format!("desfazer: {}", st.model.scene.main.undo_label().unwrap_or(""))).size(10.0).color(p.faint));
                    }
                });
            });
        });
        // errors
        if let Some(e) = st.model.error.take() {
            st.toast = Some(e);
        }
        if st.model.help {
            egui::Window::new("modelagem · atalhos").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ui.ctx(), |ui| {
                ui.label(RichText::new("Tab objeto ↔ editar · 1/2/3 vértice/aresta/face\nG/R/S mover/girar/escalar · E extrudar · I inset · Ctrl+R corte em anel\nA selecionar tudo · X excluir · M juntar · F preencher · Home enquadrar\nAlt+arrastar orbita · botão do meio orbita · Shift+botão do meio move a vista").size(12.0).color(p.text));
                if ui.button("fechar").clicked() {
                    st.model.help = false;
                }
            });
        }
        // repaint while a drag is live
        let touched = REPAINT.with(|r| r.replace(false));
        if st.model.drag.is_some() || touched {
            ui.ctx().request_repaint();
        }
    }

    fn model_viewport(&mut self, st: &mut Studio, ui: &mut egui::Ui, rect: egui::Rect, resp: &egui::Response, p: crate::theme::Palette) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, p.code_bg);
        // reference picture behind the 3D
        if st.model.show_reference {
            if let Some(r) = &st.model.reference {
                let avail = rect.shrink(12.0);
                let k = (avail.width() / r.w as f32).min(avail.height() / r.h as f32);
                let dst = egui::Rect::from_center_size(avail.center(), egui::vec2(r.w as f32 * k, r.h as f32 * k));
                painter.image(r.tex.id(), dst, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::from_white_alpha((st.model.ref_opacity.clamp(0.0, 1.0) * 255.0) as u8));
            }
        }
        // camera interactions (middle / alt) first
        let (alt, shift) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let scroll = if resp.hovered() { ui.input(|i| i.smooth_scroll_delta.y) } else { 0.0 };
        if scroll.abs() > 0.1 {
            let k = if scroll > 0.0 { 0.9 } else { 1.1 };
            st.model.camera.distance = (st.model.camera.distance * k).clamp(0.1, 500.0);
            st.model.touch(false);
        }
        if resp.dragged_by(egui::PointerButton::Middle) || (resp.dragged_by(egui::PointerButton::Primary) && alt) {
            let d = resp.drag_delta();
            if shift {
                let inv = st.model.camera.view().inv_rigid();
                let right = inv.dir(v3(1.0, 0.0, 0.0)).norm();
                let up = inv.dir(v3(0.0, 1.0, 0.0)).norm();
                let s = st.model.camera.distance * 0.002;
                st.model.camera.target += right * (-d.x * s) + up * (d.y * s);
            } else {
                st.model.camera.yaw -= d.x * 0.008;
                st.model.camera.pitch = (st.model.camera.pitch + d.y * 0.006).clamp(-1.45, 1.45);
            }
            st.model.touch(false);
        } else if resp.dragged_by(egui::PointerButton::Primary) {
            if st.model.drag.is_some() {
                if let Some(pos) = pointer {
                    st.model.update_drag(pos, rect);
                }
            }
        }
        if resp.drag_started_by(egui::PointerButton::Primary) && !alt {
            if let Some(pos) = pointer {
                let axis = st.model.gizmo_axis(pos, rect);
                // clicking an object with the select tool always selects it
                let hit_selection = st.model.select_hit(pos, rect);
                match st.model.tool {
                    Tool::Select => {
                        if !hit_selection {
                            st.model.select_at(pos, rect, shift);
                        }
                    }
                    Tool::Move | Tool::Rotate | Tool::Scale => {
                        if hit_selection || axis.is_some() {
                            st.model.start_transform(st.model.tool, pos, axis, rect);
                        } else {
                            st.model.select_at(pos, rect, shift);
                        }
                    }
                    Tool::Extrude if st.model.scene.mode == ObjectMode::Edit => {
                        let _ = st.model.select_at(pos, rect, shift);
                        st.model.start_extrude(pos, rect);
                    }
                    Tool::Inset if st.model.scene.mode == ObjectMode::Edit => {
                        let _ = st.model.select_at(pos, rect, shift);
                        st.model.start_inset(pos, rect);
                    }
                    _ => {
                        st.model.select_at(pos, rect, shift);
                    }
                }
            }
        }
        if resp.drag_stopped() {
            st.model.finish_drag();
        }
        if resp.clicked_by(egui::PointerButton::Primary) {
            if let Some(pos) = pointer {
                match st.model.tool {
                    Tool::Select => st.model.select_at(pos, rect, shift),
                    Tool::LoopCut => {
                        if st.model.scene.mode == ObjectMode::Edit {
                            let edge = st.model.hover_edge.or_else(|| st.model.near_edge(pos, rect));
                            if let Some(edge) = edge {
                                st.model.scene.main.push_undo("corte em anel");
                                let ok = st.model.scene.edit_mesh_mut().map(|bm| bm.loop_cut(edge)).unwrap_or(false);
                                if ok {
                                    st.model.scene.main.touch_geometry();
                                    st.model.touch_select();
                                    st.model.status = "corte em anel".into();
                                } else {
                                    st.model.status = "a aresta não pertence a um anel de quads".into();
                                }
                            }
                        }
                    }
                    Tool::Extrude => {
                        if st.model.scene.mode == ObjectMode::Edit {
                            st.model.extrude_click();
                        }
                    }
                    Tool::Inset => {
                        if st.model.scene.mode == ObjectMode::Edit {
                            st.model.inset_click();
                        }
                    }
                    _ => st.model.select_at(pos, rect, shift),
                }
            }
        }
        // double click enters edit on the object under the cursor
        if resp.double_clicked() {
            if st.model.scene.mode == ObjectMode::Object {
                if let Some(pos) = pointer {
                    if let Some((id, _)) = st.model.pick_object(pos, rect) {
                        st.model.scene.main.select_only(id);
                        st.model.enter_edit();
                    }
                }
            }
        }
        // hover preview of the loop cut
        st.model.hover_edge = None;
        if st.model.tool == Tool::LoopCut && st.model.scene.mode == ObjectMode::Edit {
            if let (Some(pos), true) = (pointer, resp.hovered()) {
                st.model.hover_edge = st.model.pick_edit(pos, rect).and_then(|(e, _, i)| (e == Element::Edge).then_some(i)).or_else(|| st.model.near_edge(pos, rect));
            }
        }
        // texture
        let ppp = ui.ctx().pixels_per_point();
        let tw = (rect.width() * ppp).clamp(64.0, 1800.0) as u32;
        let th = (rect.height() * ppp).clamp(64.0, 1800.0) as u32;
        let key = st.model.view_key(tw, th);
        if st.model.view_tex.as_ref().is_none_or(|(k, _)| *k != key) {
            let img = st.model.render_viewport(tw, th);
            let tex = ui.ctx().load_texture("model-view", egui::ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &img), egui::TextureOptions::LINEAR);
            st.model.view_tex = Some((key, tex));
        }
        if let Some((_, tex)) = &st.model.view_tex {
            painter.image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        // overlays: selected points and edges, gizmo, loop preview
        st.model.draw_overlays(ui, rect, p);
        // viewport labels
        let mode_label = if st.model.scene.mode == ObjectMode::Edit {
            format!("editar · {}", st.model.scene.elem.label())
        } else {
            "objeto".to_string()
        };
        painter.text(rect.min + egui::vec2(10.0, 8.0), egui::Align2::LEFT_TOP, mode_label, egui::FontId::proportional(11.5), p.muted);
        if let Some(id) = st.model.active() {
            if let Some(o) = st.model.scene.main.object(id) {
                painter.text(rect.min + egui::vec2(10.0, 24.0), egui::Align2::LEFT_TOP, &o.name, egui::FontId::proportional(13.0), p.text);
            }
        }
        // view axis in the corner
        let origin = egui::pos2(rect.left() + 34.0, rect.bottom() - 34.0);
        let inv = st.model.camera.view().inv_rigid();
        for (i, c) in [(0, Color32::from_rgb(210, 80, 70)), (1, Color32::from_rgb(80, 180, 100)), (2, Color32::from_rgb(80, 130, 220))] {
            let d = inv.dir(Model::axis_vec(i)).norm();
            let e = origin + egui::vec2(d.x, -d.y) * 22.0;
            painter.line_segment([origin, e], egui::Stroke::new(1.4_f32, c));
            painter.circle_filled(e, 2.5, c);
        }
        painter.circle_filled(origin, 2.5, p.faint);
        if resp.hovered() {
            let tip = match st.model.tool {
                Tool::Select => "clique seleciona · Shift soma · arraste com o botão do meio orbita",
                Tool::LoopCut => "clique na aresta do anel · Alt+arrastar orbita",
                _ => "arraste para transformar · Alt+arrastar orbita · Shift+roda move",
            };
            painter.text(rect.left_bottom() + egui::vec2(10.0, -8.0), egui::Align2::LEFT_BOTTOM, tip, egui::FontId::proportional(10.0), p.faint);
        }
    }

    fn model_panels(&mut self, st: &mut Studio, ui: &mut egui::Ui, p: crate::theme::Palette) {
        ui.horizontal(|ui| {
            for (i, t) in [(0, "objeto"), (1, "modificador"), (2, "material"), (3, "cena")] {
                let sel = match st.model.panel {
                    Panel::Object => i == 0,
                    Panel::Modifier => i == 1,
                    Panel::Material => i == 2,
                    Panel::Scene => i == 3,
                };
                if kit::chip(ui, None, t, sel, p).clicked() {
                    st.model.panel = match i {
                        0 => Panel::Object,
                        1 => Panel::Modifier,
                        2 => Panel::Material,
                        _ => Panel::Scene,
                    };
                }
            }
        });
        ui.add_space(6.0);
        // outliner, always at the top
        let outliner_h = 138.0;
        let (out_rect, _) = (ui.available_rect_before_wrap(), ());
        let tree = egui::Rect::from_min_max(out_rect.min, egui::pos2(out_rect.max.x, out_rect.min.y + outliner_h));
        ui.scope_builder(egui::UiBuilder::new().max_rect(tree), |ui| {
            egui::ScrollArea::vertical().id_salt("model-outliner").auto_shrink([false, true]).max_height(outliner_h).show(ui, |ui| {
                ui.label(RichText::new("cena").size(10.0).color(p.faint));
                let ids: Vec<u32> = st.model.scene.main.objects.iter().map(|o| o.id).collect();
                for id in ids {
                    let Some(o) = st.model.scene.main.object(id) else { continue };
                    let name = o.name.clone();
                    let kind = o.kind;
                    let visible = o.visible;
                    let selected = o.selected;
                    let glyph = match kind {
                        ObjectKind::Mesh => icons::SHAPES,
                        ObjectKind::Empty => icons::CIRCLE,
                        ObjectKind::Camera => icons::IMAGE,
                        ObjectKind::Light => icons::SUN,
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        let (eye_rect, eye) = ui.allocate_exact_size(egui::vec2(18.0, 20.0), Sense::click());
                        ui.painter().text(eye_rect.center(), egui::Align2::CENTER_CENTER, if visible { icons::EYE } else { icons::EYE_OFF }, kit::icon_font(11.0), if visible { p.muted } else { p.faint });
                        if eye.clicked() {
                            st.model.scene.main.set_object_visible(id, !visible);
                        }
                        let row = kit::Row::new(&name).icon(glyph).selected(selected).depth(1).show(ui, p);
                        if row.clicked() {
                            st.model.scene.main.select_only(id);
                            st.model.touch_select();
                        }
                        if row.double_clicked() && kind == ObjectKind::Mesh {
                            st.model.scene.main.select_only(id);
                            st.model.enter_edit();
                        }
                        row.context_menu(|ui| {
                            if kit::menu_item(ui, icons::FOLDER_OPEN, "editar", p) {
                                st.model.scene.main.select_only(id);
                                st.model.enter_edit();
                                ui.close();
                            }
                            if kit::menu_item(ui, icons::COPY, "duplicar", p) {
                                if let Some(new) = st.model.scene.main.duplicate_object(id) {
                                    st.model.scene.main.select_only(new);
                                }
                                st.model.touch(false);
                                ui.close();
                            }
                            if kit::menu_danger(ui, icons::TRASH_2, "excluir", p) {
                                st.model.scene.main.delete_object(id);
                                st.model.touch(false);
                                ui.close();
                            }
                        });
                    });
                }
            });
        });
        let sep = out_rect.min.y + outliner_h + 2.0;
        ui.painter().hline(out_rect.x_range(), sep, egui::Stroke::new(1.0_f32, p.border));
        let props = egui::Rect::from_min_max(egui::pos2(out_rect.min.x, sep + 5.0), out_rect.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(props), |ui| {
            egui::ScrollArea::vertical().id_salt("model-props").auto_shrink([false, false]).show(ui, |ui| match st.model.panel {
                Panel::Object => self.model_object_panel(st, ui, p),
                Panel::Modifier => self.model_modifier_panel(st, ui, p),
                Panel::Material => self.model_material_panel(st, ui, p),
                Panel::Scene => self.model_scene_panel(st, ui, p),
            });
        });
    }

    fn model_object_panel(&mut self, st: &mut Studio, ui: &mut egui::Ui, p: crate::theme::Palette) {
        let Some(id) = st.model.active() else {
            ui.label(RichText::new("nenhum objeto").size(12.0).color(p.faint));
            self.model_character_section(st, ui, p);
            return;
        };
        let Some(obj) = st.model.scene.main.object(id).cloned() else { return };
        let mut name = obj.name.clone();
        ui.label(RichText::new("objeto").size(10.5).color(p.faint));
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(170.0).font(egui::TextStyle::Body));
            if r.changed() {
                st.model.scene.main.rename_object(id, name.clone());
            }
        });
        ui.label(RichText::new(match obj.kind {
            ObjectKind::Mesh => "malha",
            ObjectKind::Empty => "vazio",
            ObjectKind::Camera => "câmera",
            ObjectKind::Light => "luz",
        }).size(10.0).color(p.muted));
        ui.add_space(6.0);
        crate::kit::section(ui, "transformar", p);
        let mut t = obj.transform.clone();
        let mut changed = false;
        let mut row = |ui: &mut egui::Ui, label: &str, v: &mut V3, speed: f32| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).size(10.5).color(p.muted));
                for c in [&mut v.x, &mut v.y, &mut v.z] {
                    ui.add(egui::DragValue::new(c).speed(speed).max_decimals(3));
                }
            });
        };
        row(ui, "posição", &mut t.location, 0.01);
        row(ui, "rotação", &mut t.rotation, 0.5);
        row(ui, "escala", &mut t.scale, 0.01);
        if ui.add(egui::Slider::new(&mut t.scale.x, 0.01..=20.0).text("escala x")).changed() {
            changed = true;
        }
        if ui.add(egui::Slider::new(&mut t.scale.y, 0.01..=20.0).text("escala y")).changed() {
            changed = true;
        }
        if ui.add(egui::Slider::new(&mut t.scale.z, 0.01..=20.0).text("escala z")).changed() {
            changed = true;
        }
        if t.location != obj.transform.location || t.rotation != obj.transform.rotation || t.scale != obj.transform.scale {
            changed = true;
        }
        if changed {
            if let Some(o) = st.model.scene.main.object_mut(id) {
                o.transform = t;
            }
            st.model.scene.main.touch_transform();
            st.model.touch(false);
        }
        ui.add_space(4.0);
        let mut visible = obj.visible;
        if ui.checkbox(&mut visible, "visível").changed() {
            st.model.scene.main.set_object_visible(id, visible);
        }
        let color = st.model.scene.main.object(id).map(|o| o.color).unwrap_or([0.6, 0.6, 0.6]);
        let mut c = color;
        if ui.color_edit_button_rgb(&mut c).changed() {
            if let Some(o) = st.model.scene.main.object_mut(id) {
                o.color = c;
            }
            st.model.touch(false);
        }
        ui.label(RichText::new("cor de visualização").size(9.5).color(p.faint));
        ui.add_space(6.0);
        self.model_character_section(st, ui, p);
        ui.add_space(6.0);
        if ui.button("ir para o centro").clicked() {
            st.model.frame();
        }
    }


    fn model_character_section(&mut self, st: &mut Studio, ui: &mut egui::Ui, p: crate::theme::Palette) {
        crate::kit::section(ui, "personagem low-poly", p);
        ui.horizontal(|ui| {
            if kit::quiet(ui, Some(icons::SHAPES), "cabeça base", p).clicked() {
                let bm = lowpoly::head(&HeadSpec::default());
                let n = bm.verts.len();
                st.model.scene.main.push_undo("cabeça base");
                let new = st.model.scene.main.add_mesh_object("cabeça", bm);
                st.model.scene.main.select_only(new);
                st.model.scene.leave_edit();
                st.model.character_report = None;
                st.model.status = format!("cabeça base: {n} vértices");
                st.model.touch(false);
                st.model.frame();
            }
            if kit::quiet(ui, Some(icons::FEATHER), "cabelo", p).clicked() {
                let hs = HairSpec::default();
                let bm = lowpoly::hair(&hs, &HeadSpec::default());
                let n = bm.faces.len();
                st.model.scene.main.push_undo("cabelo em cards");
                let new = st.model.scene.main.add_mesh_object("cabelo", bm);
                st.model.scene.main.select_only(new);
                st.model.scene.leave_edit();
                st.model.character_report = None;
                st.model.status = format!("cabelo: {n} faces");
                st.model.touch(false);
            }
        });
        if kit::quiet(ui, Some(icons::CHECK), "checar malha", p).clicked() {
            if let Some(id) = st.model.active() {
                if let Some(bm) = st.model.scene.main.object_mesh(id) {
                    let r = lowpoly::report(bm);
                    st.model.character_report = Some(format!(
                        "{} vértices · {} faces · {:.1}% quads · {} tris\nsimetria {:.5} · {} bordas abertas · {} normais\n{}",
                        r.verts, r.faces, r.quad_ratio * 100.0, r.tris, r.symmetry_error, r.boundary_edges, r.normal_issues, r.verdict
                    ));
                }
            }
        }
        if let Some(r) = &st.model.character_report {
            ui.label(RichText::new(r).size(10.0).color(p.muted));
        }
    }

    fn model_modifier_panel(&mut self, st: &mut Studio, ui: &mut egui::Ui, p: crate::theme::Palette) {
        let Some(id) = st.model.active() else {
            ui.label(RichText::new("nenhum objeto").size(12.0).color(p.faint));
            self.model_character_section(st, ui, p);
            return;
        };
        let count = st.model.scene.main.object(id).map(|o| o.modifiers.len()).unwrap_or(0);
        let mut remove = None;
        let mut moveit = None;
        for i in 0..count {
            let Some(mut md) = st.model.scene.main.object(id).and_then(|o| o.modifiers.get(i).cloned()) else { break };
            let label = md.label();
            let mut changed = false;
            egui::Frame::new().fill(p.bg_secondary).corner_radius(7.0).inner_margin(7.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}. {}", i + 1, label)).size(11.5).color(p.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if kit::icon_button_sized(ui, icons::X, "Remover", false, p, 20.0, 11.0).clicked() {
                            remove = Some(i);
                        }
                        if kit::icon_button_sized(ui, icons::ARROW_UP, "Subir", false, p, 20.0, 11.0).clicked() {
                            moveit = Some((i, true));
                        }
                        if kit::icon_button_sized(ui, icons::ARROW_DOWN, "Descer", false, p, 20.0, 11.0).clicked() {
                            moveit = Some((i, false));
                        }
                    });
                });
                match &mut md {
                    Modifier::Subsurf { levels } => {
                        changed |= ui.add(egui::Slider::new(levels, 0..=4).text("níveis")).changed();
                    }
                    Modifier::Mirror { axis, merge } => {
                        ui.horizontal(|ui| {
                            for (a, l) in [(0, "X"), (1, "Y"), (2, "Z")] {
                                if kit::chip(ui, None, l, *axis == a, p).clicked() {
                                    *axis = a;
                                    changed = true;
                                }
                            }
                        });
                        changed |= ui.add(egui::Slider::new(merge, 0.0..=0.5).text("juntar no plano")).changed();
                    }
                    Modifier::Array { count, offset } => {
                        changed |= ui.add(egui::Slider::new(count, 1..=32).text("cópias")).changed();
                        for (k, l) in ["x", "y", "z"].iter().enumerate() {
                            changed |= ui.add(egui::DragValue::new(&mut offset[k]).speed(0.01).prefix(format!("{l} "))).changed();
                        }
                    }
                    Modifier::Solidify { thickness } => {
                        changed |= ui.add(egui::Slider::new(thickness, 0.001..=2.0).text("espessura")).changed();
                    }
                    Modifier::Bevel { width } => {
                        changed |= ui.add(egui::Slider::new(width, 0.001..=1.0).text("largura")).changed();
                    }
                }
            });
            if changed {
                if let Some(o) = st.model.scene.main.object_mut(id) {
                    if i < o.modifiers.len() {
                        o.modifiers[i] = md;
                    }
                }
                st.model.scene.main.touch_geometry();
                st.model.touch(false);
            }
            ui.add_space(3.0);
        }
        if let Some(i) = remove {
            st.model.scene.main.remove_modifier(id, i);
            st.model.touch(false);
        }
        if let Some((i, up)) = moveit {
            st.model.scene.main.move_modifier(id, i, up);
            st.model.touch(false);
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (k, l) in [(0, "subsurf"), (1, "espelho"), (2, "matriz"), (3, "espessura"), (4, "chanfro")] {
                if kit::chip(ui, None, l, false, p).clicked() {
                    let md = match k {
                        0 => Modifier::Subsurf { levels: 1 },
                        1 => Modifier::Mirror { axis: 0, merge: 0.001 },
                        2 => Modifier::Array { count: 2, offset: [2.2, 0.0, 0.0] },
                        3 => Modifier::Solidify { thickness: 0.05 },
                        _ => Modifier::Bevel { width: st.model.bevel_width },
                    };
                    st.model.scene.main.add_modifier(id, md);
                    st.model.touch(false);
                }
            }
        });
        ui.label(RichText::new("A pilha é avaliada de cima para baixo; a malha original fica intacta no modo editar.").size(9.5).color(p.faint));
    }

    fn model_material_panel(&mut self, st: &mut Studio, ui: &mut egui::Ui, p: crate::theme::Palette) {
        let Some(id) = st.model.active() else { return };
        let slots = st.model.scene.main.object(id).map(|o| o.materials.clone()).unwrap_or_default();
        let mut add = false;
        for slot in &slots {
            let Some((mat_name, mut color, mut rough, mut metal, image)) = st.model.scene.main.materials.iter().find(|m| m.id == *slot).map(|m| (m.name.clone(), m.base_color, m.roughness, m.metallic, m.image.clone())) else { continue };
            let mut changed = false;
            ui.horizontal(|ui| {
                changed |= ui.color_edit_button_rgb(&mut color).changed();
                ui.label(RichText::new(&mat_name).size(11.0).color(p.text));
            });
            changed |= ui.add(egui::Slider::new(&mut rough, 0.0..=1.0).text("rugosidade")).changed();
            changed |= ui.add(egui::Slider::new(&mut metal, 0.0..=1.0).text("metálico")).changed();
            if let Some(img) = &image {
                ui.label(RichText::new(Path::new(img).file_name().and_then(|s| s.to_str()).unwrap_or("textura")).size(9.5).color(p.faint));
            }
            if ui.button("textura da biblioteca…").clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("imagens", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                    st.model.use_texture(&f);
                }
            }
            if changed {
                if let Some(m) = st.model.scene.main.materials.iter_mut().find(|m| m.id == *slot) {
                    m.base_color = color;
                    m.roughness = rough;
                    m.metallic = metal;
                }
                st.model.touch(false);
            }
            ui.add_space(4.0);
        }
        if ui.button("novo material").clicked() {
            add = true;
        }
        if add {
            let idm = st.model.scene.main.add_material("material", [0.7, 0.62, 0.5]);
            if let Some(obj) = st.model.scene.main.object_mut(id) {
                obj.materials.push(idm);
            }
            st.model.touch(false);
        }
        ui.label(RichText::new("Com o modo face ativo, mostra/oculta o slot da face selecionada.").size(9.5).color(p.faint));
    }

    fn model_scene_panel(&mut self, st: &mut Studio, ui: &mut egui::Ui, p: crate::theme::Palette) {
        ui.label(RichText::new("referência").size(10.5).color(p.faint));
        ui.horizontal(|ui| {
            if ui.button("imagem…").clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("imagens", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                    if let Err(e) = st.model.set_reference(ui.ctx(), &f) {
                        st.model.error = Some(e);
                    }
                }
            }
            if st.model.reference.is_some() && ui.button("tirar").clicked() {
                st.model.reference = None;
            }
        });
        if let Some(r) = &st.model.reference {
            ui.label(RichText::new(format!("{} · {} × {}", r.name, r.w, r.h)).size(10.0).color(p.muted));
            ui.checkbox(&mut st.model.show_reference, "mostrar atrás do modelo");
            ui.add(egui::Slider::new(&mut st.model.ref_opacity, 0.05..=1.0).text("opacidade"));
        }
        ui.add_space(6.0);
        crate::kit::section(ui, "vista", p);
        ui.checkbox(&mut st.model.show_grid, "grade");
        ui.checkbox(&mut st.model.show_axes, "eixos");
        ui.checkbox(&mut st.model.wire, "mostrar fios");
        ui.checkbox(&mut st.model.camera.ortho, "ortográfica");
        ui.add(egui::Slider::new(&mut st.model.camera.fov, 18.0..=80.0).text("campo de visão").suffix("°"));
        ui.add_space(6.0);
        crate::kit::section(ui, "malha", p);
        ui.add(egui::Slider::new(&mut st.model.prim_size, 0.2..=20.0).text("tamanho do novo objeto"));
        if let Some(id) = st.model.active() {
            let (v, e, f) = st.model.scene.main.object_mesh(id).map(|bm| (bm.verts.len(), bm.edges.len(), bm.faces.len())).unwrap_or((0, 0, 0));
            ui.label(RichText::new(format!("{v} vértices · {e} arestas · {f} faces")).size(10.5).color(p.muted));
        }
    }

}

// helpers used by the viewport, split out to keep the borrows short
impl Model {
    fn near_edge(&self, pos: egui::Pos2, rect: egui::Rect) -> Option<usize> {
        let id = self.scene.edit_object?;
        let obj = self.scene.main.object(id)?;
        let bm = self.scene.main.object_mesh(id)?;
        let world = obj.transform.matrix();
        let proj = |p: V3| self.camera.project(world.point(p), rect.width(), rect.height()).map(|q| egui::pos2(rect.left() + q[0], rect.top() + q[1]));
        let mut best: Option<(f32, usize)> = None;
        for (i, e) in bm.edges.iter().enumerate() {
            if let (Some(a), Some(b)) = (proj(bm.verts[e.a as usize].co), proj(bm.verts[e.b as usize].co)) {
                let d = dist_to_segment(pos, a, b);
                if d < 9.0 && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, i));
                }
            }
        }
        best.map(|(_, i)| i)
    }

    fn select_hit(&self, pos: egui::Pos2, rect: egui::Rect) -> bool {
        // "the pointer is over something that is already part of the
        // selection" — clicking an unselected element must select it first,
        // not start a transform with an empty selection.
        if self.scene.mode == ObjectMode::Edit {
            let Some((elem, id, i)) = self.pick_edit(pos, rect) else { return false };
            let Some(bm) = self.scene.main.object_mesh(id) else { return false };
            match elem {
                Element::Vertex => bm.verts.get(i).is_some_and(|v| v.sel),
                Element::Edge => bm.edges.get(i).is_some_and(|e| e.sel),
                Element::Face => bm.faces.get(i).is_some_and(|f| f.sel),
            }
        } else {
            self.pick_object(pos, rect).is_some_and(|(id, _)| self.scene.main.object(id).is_some_and(|o| o.selected))
        }
    }

    fn draw_overlays(&self, ui: &mut egui::Ui, rect: egui::Rect, p: crate::theme::Palette) {
        let painter = ui.painter_at(rect);
        let Some(id) = self.scene.edit_object else {
            for o in &self.scene.main.objects {
                if o.kind == ObjectKind::Empty && o.visible {
                    if let Some(q) = self.camera.project(o.transform.location, rect.width(), rect.height()) {
                        let c = egui::pos2(rect.left() + q[0], rect.top() + q[1]);
                        painter.circle_stroke(c, 5.0, egui::Stroke::new(1.3_f32, if o.selected { p.accent_strong } else { p.muted }));
                        painter.line_segment([c - egui::vec2(7.0, 0.0), c + egui::vec2(7.0, 0.0)], egui::Stroke::new(0.8_f32, p.faint));
                        painter.line_segment([c - egui::vec2(0.0, 7.0), c + egui::vec2(0.0, 7.0)], egui::Stroke::new(0.8_f32, p.faint));
                    }
                }
            }
            if let Some((_, c, ends)) = self.gizmo(rect) {
                for (i, e) in ends.iter().enumerate() {
                    if let Some(e) = e {
                        let col = match i {
                            0 => Color32::from_rgb(220, 90, 80),
                            1 => Color32::from_rgb(90, 190, 110),
                            _ => Color32::from_rgb(90, 140, 230),
                        };
                        painter.line_segment([c, *e], egui::Stroke::new(2.0_f32, col));
                        painter.circle_filled(*e, 3.0, col);
                    }
                }
                painter.circle_stroke(c, 4.0, egui::Stroke::new(1.5_f32, p.text));
            }
            return;
        };
        let Some(obj) = self.scene.main.object(id) else { return };
        let Some(bm) = self.scene.main.object_mesh(id) else { return };
        let world = obj.transform.matrix();
        let proj = |p: V3| self.camera.project(world.point(p), rect.width(), rect.height()).map(|q| egui::pos2(rect.left() + q[0], rect.top() + q[1]));
        if bm.verts.len() <= 20_000 {
            if self.scene.elem == Element::Vertex {
                for (i, v) in bm.verts.iter().enumerate() {
                    if let Some(q) = proj(v.co) {
                        let sel = v.sel;
                        let r = if sel { 3.2 } else { 1.5 };
                        painter.circle_filled(q, r, if sel { Color32::from_rgb(250, 165, 50) } else { p.muted });
                    }
                    let _ = i;
                }
            }
            if self.scene.elem == Element::Edge {
                for e in &bm.edges {
                    if !e.sel {
                        continue;
                    }
                    if let (Some(a), Some(b)) = (proj(bm.verts[e.a as usize].co), proj(bm.verts[e.b as usize].co)) {
                        painter.line_segment([a, b], egui::Stroke::new(2.2_f32, Color32::from_rgb(250, 160, 45)));
                    }
                }
            }
        }
        if self.tool == Tool::LoopCut {
            if let Some(e) = self.hover_edge {
                if let Some(edge) = bm.edges.get(e) {
                    if let (Some(a), Some(b)) = (proj(bm.verts[edge.a as usize].co), proj(bm.verts[edge.b as usize].co)) {
                        painter.line_segment([a, b], egui::Stroke::new(2.5_f32, p.accent_strong));
                    }
                }
            }
        }
        if let Some((_, c, ends)) = self.gizmo(rect) {
            for (i, e) in ends.iter().enumerate() {
                if let Some(e) = e {
                    let col = match i {
                        0 => Color32::from_rgb(220, 90, 80),
                        1 => Color32::from_rgb(90, 190, 110),
                        _ => Color32::from_rgb(90, 140, 230),
                    };
                    painter.line_segment([c, *e], egui::Stroke::new(2.0_f32, col));
                    painter.circle_filled(*e, 3.0, col);
                }
            }
            painter.circle_stroke(c, 4.0, egui::Stroke::new(1.5_f32, p.text));
        }
    }

    fn subdivide(&mut self) {
        if self.scene.mode != ObjectMode::Edit {
            return;
        }
        self.scene.main.push_undo("subdividir");
        if let Some(bm) = self.scene.edit_mesh_mut() {
            bm.subdivide_selected_faces();
            self.scene.main.touch_geometry();
        }
        self.touch_select();
        self.status = "faces subdivididas".into();
    }

    fn extrude_click(&mut self) {
        if self.scene.mode != ObjectMode::Edit {
            return;
        }
        self.scene.main.push_undo("extrudar");
        if let Some(bm) = self.scene.edit_mesh_mut() {
            if !bm.selected_faces().is_empty() {
                bm.extrude_region(0.2);
                self.scene.main.touch_geometry();
                self.touch_select();
                self.status = "extrusão de 0,2".into();
            }
        }
    }

    fn inset_click(&mut self) {
        if self.scene.mode != ObjectMode::Edit {
            return;
        }
        self.scene.main.push_undo("inset");
        if let Some(bm) = self.scene.edit_mesh_mut() {
            if !bm.selected_faces().is_empty() {
                let amount = self.inset_amount;
                bm.inset_selected_faces(amount, 0.0);
                self.scene.main.touch_geometry();
                self.touch_select();
                self.status = format!("inset de {amount:.2}");
            }
        }
    }
}
