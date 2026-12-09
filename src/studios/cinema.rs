//! Cinema studio: an EffectCraft-style composition, keyframes and render.
//!
//! The engine is `techne_core::compositor` (pure Rust, tiny-skia). It imports
//! EffectCraft `.ecproj` files, plays a preview at the playhead and exports
//! the composition to MP4 through ffmpeg.

use crate::app::App;
use crate::studios::{header, Studio};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use techne_core::native::{Kind, Package};
use techne_core::motion::{AlignEdge, Bounds, EaseCurve, Response, ResponseMode, PRESETS};
use techne_core::compositor::{
    Animated, Blend, Comp, Effect, FontFace, Interp, Interpolate, Layer, LayerKind, RenderCache, ShapeKind, ShapeSpec, TextSpec,
};

pub struct Cinema {
    pub downloads: crate::studios::download::Downloads,
    pub comp: Comp,
    pub rel: Option<String>,
    pub projects: Vec<String>,
    pub selected: Option<usize>,
    /// The layers the align and quick panels act on, by id: the command-click
    /// selection EDITKIT made normal.
    pub multi: Vec<u64>,
    pub tab: Tab,
    /// The sprite light shared with the dev studio's game tool.
    pub light: crate::studios::light::LightTool,
    pub keysel: Option<KeySel>,
    pub ease_clip: Option<EaseCurve>,
    pub align_to_selection: bool,
    pub align_margin: f32,
    pub align_gap: f32,
    pub quick: QuickPreset,
    pub quick_dir: QuickDir,
    pub quick_dur: f32,
    pub quick_step: f32,
    pub bpm: f32,
    pub beat_offset: f64,
    pub snap_beats: bool,
    pub time: f64,
    pub playing: bool,
    /// Fit factor of the viewer (1.0 = fit the window).
    pub zoom: f32,
    pub safe: bool,
    pub dirty: bool,
    pub status: Option<String>,
    pub new_name: String,
    #[allow(dead_code)]
    pub exported: bool,
    export: Option<Receiver<Result<PathBuf, String>>>,
    preview: Option<(u64, f64, egui::TextureHandle)>,
    cache: RenderCache,
    revision: u64,
    tick: Instant,
    import_open: bool,
    error: Option<String>,
}

impl Default for Cinema {
    fn default() -> Self {
        // A start tab for layout screenshots, the same way TECHNE_CINEMA_TIME
        // pins the playhead.
        let tab = match std::env::var("TECHNE_CINEMA_TAB").ok().as_deref() {
            Some("curva") | Some("curve") => Tab::Curve,
            Some("alinhar") | Some("align") => Tab::Align,
            Some("rapido") | Some("quick") => Tab::Quick,
            Some("luz") | Some("light") => Tab::Light,
            _ => Tab::Layer,
        };
        Cinema {
            downloads: crate::studios::download::Downloads::default(),
            comp: Comp::default(),
            rel: None,
            projects: Vec::new(),
            selected: None,
            multi: Vec::new(),
            tab,
            light: crate::studios::light::LightTool::default(),
            keysel: None,
            ease_clip: None,
            align_to_selection: false,
            align_margin: 0.0,
            align_gap: 12.0,
            quick: QuickPreset::FadeIn,
            quick_dir: QuickDir::Below,
            quick_dur: 0.6,
            quick_step: 0.08,
            bpm: 120.0,
            beat_offset: 0.0,
            snap_beats: true,
            time: 0.0,
            playing: false,
            zoom: 1.0,
            safe: false,
            dirty: false,
            status: None,
            new_name: String::new(),
            exported: false,
            export: None,
            preview: None,
            cache: RenderCache::default(),
            revision: 1,
            tick: Instant::now(),
            import_open: false,
            error: None,
        }
    }
}

impl Cinema {
    pub fn refresh(&mut self, root: &Path) {
        self.projects = Comp::list(root);
    }

    pub fn save(&mut self, root: &Path) {
        if let Some(rel) = &self.rel {
            if let Err(e) = self.comp.save(root, rel) {
                self.error = Some(e);
            } else {
                self.dirty = false;
            }
        }
    }

    pub fn open(&mut self, root: &Path, rel: &str) {
        let abs = root.join(rel);
        match std::fs::read_to_string(&abs) {
            Ok(text) => {
                if rel.to_lowercase().ends_with(".tcinema") {
                    let bytes = std::fs::read(&abs).unwrap_or_default();
                    match Package::from_bytes(&bytes).and_then(|p| serde_json::from_value::<Comp>(p.content).map_err(|e| e.to_string())) {
                        Ok(c) => {
                            self.comp = c;
                            self.rel = Some(Comp::rel(&self.comp.name));
                            self.dirty = true;
                            self.status = Some(format!("Aberto de {rel}."));
                        }
                        Err(e) => { self.error = Some(e); return; }
                    }
                } else if rel.to_lowercase().ends_with(".ecproj") {
                    match techne_core::compositor::from_ecproj(&text) {
                        Ok(mut c) => {
                            c.name = c.name.trim().to_string();
                            self.rel = Some(Comp::rel(&c.name));
                            self.comp = c;
                            self.dirty = true;
                            self.status = Some(format!("Importado de {rel}; salve como composição do techne."));
                        }
                        Err(e) => self.error = Some(format!("Não consegui importar o .ecproj: {e}")),
                    }
                } else {
                    match Comp::load(root, rel) {
                        Ok(c) => {
                            self.comp = c;
                            self.rel = Some(rel.to_string());
                            self.dirty = false;
                            self.status = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                self.selected = self.comp.layers.last().map(|_| self.comp.layers.len() - 1);
                self.multi = self.selected.and_then(|i| self.comp.layers.get(i)).map(|l| vec![l.id]).unwrap_or_default();
                self.keysel = None;
                self.time = std::env::var("TECHNE_CINEMA_TIME").ok().and_then(|t| t.parse().ok()).unwrap_or(0.0);
                self.playing = false;
                self.cache.clear();
                self.revision += 1;
                self.preview = None;
            }
            Err(e) => self.error = Some(format!("{rel}: {e}")),
        }
    }

    pub fn create(&mut self, root: &Path, name: &str) {
        let name = if name.trim().is_empty() { "composição" } else { name.trim() };
        let mut c = Comp::new(name, 1080, 1920, 30.0, 5.0);
        c.background = [0.07, 0.07, 0.09, 1.0];
        let n = c.add(LayerKind::Text { text: TextSpec { text: "techne".into(), size: 160.0, ..Default::default() } });
        c.layers[n].transform.position = Animated::new([540.0, 960.0]);
        self.comp = c;
        self.rel = Some(Comp::rel(name));
        self.selected = self.comp.layers.len().checked_sub(1);
        self.multi = self.comp.layers.last().map(|l| vec![l.id]).unwrap_or_default();
        self.keysel = None;
        self.time = 0.0;
        self.dirty = true;
        self.cache.clear();
        self.revision += 1;
        self.preview = None;
        self.save(root);
        self.refresh(root);
    }

    fn bump(&mut self) {
        self.revision += 1;
        self.dirty = true;
    }

    fn ensure_preview(&mut self, ctx: &egui::Context, root: &Path) {
        let t = self.time.clamp(0.0, self.comp.duration);
        let key = (self.revision, (t * 100.0).round() / 100.0);
        if self.preview.as_ref().is_some_and(|(r, tt, _)| *r == key.0 && (*tt - key.1).abs() < 1e-4) {
            return;
        }
        let scale = (720.0 / self.comp.width.max(1) as f32).clamp(0.2, 1.0);
        if let Some(p) = self.comp.render(root, t, scale, &mut self.cache) {
            let (w, h) = (p.width() as usize, p.height() as usize);
            let mut rgba = Vec::with_capacity(w * h * 4);
            for px in p.data().chunks_exact(4) {
                let a = px[3] as u16;
                if a == 0 {
                    rgba.extend_from_slice(&[0, 0, 0, 0]);
                } else {
                    rgba.extend_from_slice(&[((px[0] as u16 * 255) / a).min(255) as u8, ((px[1] as u16 * 255) / a).min(255) as u8, ((px[2] as u16 * 255) / a).min(255) as u8, px[3]]);
                }
            }
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            let tex = ctx.load_texture("cinema-frame", img, egui::TextureOptions::LINEAR);
            self.preview = Some((key.0, key.1, tex));
        }
    }

    fn poll_export(&mut self, root: &Path) {
        let Some(rx) = &self.export else { return };
        match rx.try_recv() {
            Ok(Ok(path)) => {
                self.status = Some(format!("Filme exportado: {}", path.display()));
                self.export = None;
                self.exported = true;
                self.refresh(root);
            }
            Ok(Err(e)) => {
                self.error = Some(e);
                self.export = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("A exportação terminou sem resposta.".into());
                self.export = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn busy_add(&mut self, rel: &str) {
        // the media list owns the bin; a downloaded file is already in the vault
        if let Some(m) = self.comp.layers.iter_mut().find(|l| l.name == rel) {
            let _ = m;
        }
    }

    fn add_menu_layer(&mut self, kind: LayerKind) {
        let i = self.comp.add(kind);
        self.selected = Some(i);
        self.multi = self.comp.layers.get(i).map(|l| vec![l.id]).unwrap_or_default();
        self.bump();
    }

    fn duplicate_layer(&mut self) {
        let Some(i) = self.selected else { return };
        let Some(l) = self.comp.layers.get(i).cloned() else { return };
        let mut l = l;
        l.id = self.comp.next_id.max(1);
        self.comp.next_id = l.id + 1;
        l.name = format!("{} cópia", l.name);
        self.comp.layers.insert(i + 1, l);
        self.selected = Some(i + 1);
        self.multi = self.comp.layers.get(i + 1).map(|l| vec![l.id]).unwrap_or_default();
        self.bump();
    }

    /// The rows the align and quick panels act on: the command-click set, or
    /// the inspector's layer when nothing was toggled.
    fn selection(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .comp
            .layers
            .iter()
            .enumerate()
            .filter(|(_, l)| self.multi.contains(&l.id))
            .map(|(i, _)| i)
            .collect();
        if out.is_empty() {
            if let Some(i) = self.selected.filter(|i| *i < self.comp.layers.len()) {
                out.push(i);
            }
        }
        out.sort_unstable();
        out
    }

    fn sync_multi(&mut self) {
        let live: Vec<u64> = self.comp.layers.iter().map(|l| l.id).collect();
        self.multi.retain(|id| live.contains(id));
        if self.multi.is_empty() {
            if let Some(l) = self.selected.and_then(|i| self.comp.layers.get(i)) {
                self.multi.push(l.id);
            }
        }
        if let Some(k) = self.keysel {
            let ok = self.comp.layers.iter().find(|l| l.id == k.layer).is_some_and(|l| k.index < k.prop.len_of(l));
            if !ok {
                self.keysel = None;
            }
        }
    }

    /// Where a layer's content sits on screen; the align panel's unit.
    fn bounds_of(&self, i: usize, root: &Path) -> Option<Bounds> {
        self.comp.layers.get(i).map(|l| self.comp.layer_bounds(l, self.time, root))
    }

    fn target_bounds(&self, root: &Path, idxs: &[usize]) -> Bounds {
        let m = self.align_margin.max(0.0);
        let whole = || Bounds::new(self.comp.width as f32 / 2.0, self.comp.height as f32 / 2.0, (self.comp.width as f32 - m * 2.0).max(1.0), (self.comp.height as f32 - m * 2.0).max(1.0));
        if self.align_to_selection && idxs.len() > 1 {
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for &i in idxs {
                if let Some(b) = self.bounds_of(i, root).filter(|b| b.w > 0.001 && b.h > 0.001) {
                    min_x = min_x.min(b.left());
                    min_y = min_y.min(b.top());
                    max_x = max_x.max(b.right());
                    max_y = max_y.max(b.bottom());
                }
            }
            if min_x.is_finite() && min_y.is_finite() {
                return Bounds::new((min_x + max_x) / 2.0, (min_y + max_y) / 2.0, (max_x - min_x).max(0.0), (max_y - min_y).max(0.0));
            }
        }
        whole()
    }

    fn align(&mut self, edge: AlignEdge, root: &Path) {
        let idxs = self.selection();
        if idxs.is_empty() {
            return;
        }
        let target = self.target_bounds(root, &idxs);
        for &i in &idxs {
            let b = self.comp.layer_bounds(&self.comp.layers[i], self.time, root);
            let new_c = techne_core::motion::aligned_center(edge, target, [b.w, b.h]);
            let local = self.comp.layers[i].local(self.time);
            let pos = self.comp.layers[i].transform.position.at(local);
            set_vec2_at(&mut self.comp.layers[i].transform.position, local, [pos[0] + new_c[0] - b.cx, pos[1] + new_c[1] - b.cy]);
        }
        self.bump();
    }

    fn distribute_axis(&mut self, horizontal: bool, use_gap: bool, root: &Path) {
        let idxs = self.selection();
        if idxs.len() < 2 {
            return;
        }
        let bounds: Vec<Bounds> = idxs.iter().filter_map(|&i| self.bounds_of(i, root)).collect();
        if bounds.len() != idxs.len() {
            return;
        }
        let mut centers: Vec<f32> = bounds.iter().map(|b| if horizontal { b.cx } else { b.cy }).collect();
        let sizes: Vec<f32> = bounds.iter().map(|b| if horizontal { b.w } else { b.h }).collect();
        if use_gap {
            techne_core::motion::spread(&mut centers, &sizes, self.align_gap);
        } else {
            techne_core::motion::distribute(&mut centers, &sizes);
        }
        for (n, &i) in idxs.iter().enumerate() {
            let b = bounds[n];
            let local = self.comp.layers[i].local(self.time);
            let pos = self.comp.layers[i].transform.position.at(local);
            let mut v = pos;
            if horizontal {
                v[0] += centers[n] - b.cx;
            } else {
                v[1] += centers[n] - b.cy;
            }
            set_vec2_at(&mut self.comp.layers[i].transform.position, local, v);
        }
        self.bump();
    }

    fn stack(&mut self, horizontal: bool, root: &Path) {
        let idxs = self.selection();
        if idxs.len() < 2 {
            return;
        }
        let bounds: Vec<Bounds> = idxs.iter().map(|&i| self.comp.layer_bounds(&self.comp.layers[i], self.time, root)).collect();
        let mut order: Vec<usize> = (0..idxs.len()).collect();
        order.sort_by(|&a, &b| {
            let (x, y) = if horizontal { (bounds[a].cx, bounds[b].cx) } else { (bounds[a].cy, bounds[b].cy) };
            x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut cursor = order
            .iter()
            .map(|&n| if horizontal { bounds[n].left() } else { bounds[n].top() })
            .fold(f32::INFINITY, f32::min);
        let cross = if horizontal { bounds[order[0]].cy } else { bounds[order[0]].cx };
        for n in order {
            let b = bounds[n];
            let size = if horizontal { b.w } else { b.h };
            let along = cursor + size / 2.0;
            cursor += size + self.align_gap;
            let new_center = if horizontal { [along, cross] } else { [cross, along] };
            let local = self.comp.layers[idxs[n]].local(self.time);
            let pos = self.comp.layers[idxs[n]].transform.position.at(local);
            set_vec2_at(&mut self.comp.layers[idxs[n]].transform.position, local, [pos[0] + new_center[0] - b.cx, pos[1] + new_center[1] - b.cy]);
        }
        self.bump();
    }

    fn match_size(&mut self, root: &Path) {
        let idxs = self.selection();
        if idxs.len() < 2 {
            return;
        }
        let ref_size = {
            let r = &self.comp.layers[idxs[0]];
            let content = self.comp.content_size(r, root);
            let s = r.transform.scale.at(r.local(self.time));
            [content[0] * s[0].abs() / 100.0, content[1] * s[1].abs() / 100.0]
        };
        for &i in &idxs[1..] {
            let own = self.comp.content_size(&self.comp.layers[i], root);
            if own[0] <= 0.1 || own[1] <= 0.1 {
                continue;
            }
            let local = self.comp.layers[i].local(self.time);
            let scale = [ref_size[0] / own[0] * 100.0, ref_size[1] / own[1] * 100.0];
            set_vec2_at(&mut self.comp.layers[i].transform.scale, local, scale);
        }
        self.bump();
    }

    fn flip(&mut self, horizontal: bool) {
        let idxs = self.selection();
        for &i in &idxs {
            let local = self.comp.layers[i].local(self.time);
            let mut s = self.comp.layers[i].transform.scale.at(local);
            if horizontal {
                s[0] = -s[0];
            } else {
                s[1] = -s[1];
            }
            set_vec2_at(&mut self.comp.layers[i].transform.scale, local, s);
        }
        self.bump();
    }

    /// BeatIt: fill the ruler with the beats of a tempo grid. The markers
    /// are guides, not keys — the snap in the ruler uses them.
    fn make_beats(&mut self) {
        let bpm = self.bpm.clamp(20.0, 300.0) as f64;
        let step = 60.0 / bpm;
        let mut t = self.beat_offset.max(0.0);
        let mut out = Vec::new();
        while t <= self.comp.duration + 1e-6 && out.len() < 4096 {
            out.push(t);
            t += step;
        }
        self.comp.markers = out;
        self.bump();
    }

    fn apply_quick(&mut self) {
        let idxs = self.selection();
        if idxs.is_empty() {
            return;
        }
        let dur = self.quick_dur.clamp(0.05, 30.0) as f64;
        let dir = self.quick_dir;
        let amount = (self.comp.width.min(self.comp.height) as f32 * 0.12).max(48.0);
        let base_start = idxs.first().map(|i| self.comp.layers[*i].start).unwrap_or(0.0);
        for (n, &i) in idxs.iter().enumerate() {
            let layer = &mut self.comp.layers[i];
            let base_op = layer.opacity.at(0.0);
            let base_pos = layer.transform.position.at(0.0);
            let base_scale = layer.transform.scale.at(0.0);
            let base_rot = layer.transform.rotation.at(0.0);
            match self.quick {
                QuickPreset::FadeIn => {
                    key_with_ease(&mut layer.opacity, 0.0, 0.0, Interp::EaseOut, EaseCurve::EASE_OUT);
                    key_with_ease(&mut layer.opacity, dur, base_op, Interp::EaseInOut, EaseCurve::EASE_OUT);
                }
                QuickPreset::FadeOut => {
                    let local_end = if layer.out_point > 0.0 { layer.out_point } else { self.comp.duration - layer.start };
                    let t = (local_end - dur).max(0.0);
                    key_with_ease(&mut layer.opacity, t, base_op, Interp::EaseIn, EaseCurve::EASE_IN);
                    key_with_ease(&mut layer.opacity, t + dur, 0.0, Interp::EaseInOut, EaseCurve::EASE_IN);
                }
                QuickPreset::Pop => {
                    key_with_ease(&mut layer.opacity, 0.0, 0.0, Interp::EaseOut, EaseCurve::EASE_OUT);
                    key_with_ease(&mut layer.opacity, dur, base_op, Interp::EaseInOut, EaseCurve::EASE_OUT);
                    key_with_ease(&mut layer.transform.scale, 0.0, [base_scale[0] * 0.4, base_scale[1] * 0.4], Interp::EaseOut, EaseCurve::BACK_OUT);
                    key_with_ease(&mut layer.transform.scale, dur, base_scale, Interp::EaseInOut, EaseCurve::BACK_OUT);
                }
                QuickPreset::Slide => {
                    let off = match dir {
                        QuickDir::Below => [0.0, amount],
                        QuickDir::Above => [0.0, -amount],
                        QuickDir::Left => [-amount, 0.0],
                        QuickDir::Right => [amount, 0.0],
                    };
                    key_with_ease(&mut layer.opacity, 0.0, 0.0, Interp::EaseOut, EaseCurve::EASE_OUT);
                    key_with_ease(&mut layer.opacity, dur, base_op, Interp::EaseInOut, EaseCurve::EASE_OUT);
                    key_with_ease(&mut layer.transform.position, 0.0, [base_pos[0] + off[0], base_pos[1] + off[1]], Interp::EaseOut, EaseCurve::BACK_OUT);
                    key_with_ease(&mut layer.transform.position, dur, base_pos, Interp::EaseInOut, EaseCurve::BACK_OUT);
                }
                QuickPreset::Spin => {
                    key_with_ease(&mut layer.opacity, 0.0, 0.0, Interp::EaseOut, EaseCurve::EASE_OUT);
                    key_with_ease(&mut layer.opacity, dur, base_op, Interp::EaseInOut, EaseCurve::EASE_OUT);
                    key_with_ease(&mut layer.transform.rotation, 0.0, base_rot - 90.0, Interp::EaseOut, EaseCurve::BACK_OUT);
                    key_with_ease(&mut layer.transform.rotation, dur, base_rot, Interp::EaseInOut, EaseCurve::BACK_OUT);
                }
                QuickPreset::Drop => {
                    key_with_ease(&mut layer.opacity, 0.0, 0.0, Interp::EaseOut, EaseCurve::EASE_OUT);
                    key_with_ease(&mut layer.opacity, dur, base_op, Interp::EaseInOut, EaseCurve::EASE_OUT);
                    key_with_ease(&mut layer.transform.position, 0.0, [base_pos[0], base_pos[1] - amount * 1.6], Interp::EaseOut, EaseCurve::BounceOut);
                    key_with_ease(&mut layer.transform.position, dur, base_pos, Interp::EaseInOut, EaseCurve::BounceOut);
                }
                QuickPreset::Stagger => {
                    layer.start = base_start + n as f64 * self.quick_step as f64;
                }
                QuickPreset::Clear => {
                    layer.opacity.keys.clear();
                    layer.transform.position.keys.clear();
                    layer.transform.scale.keys.clear();
                    layer.transform.rotation.keys.clear();
                }
            }
        }
        self.bump();
    }
}

fn set_vec2_at(a: &mut Animated<[f32; 2]>, local: f64, v: [f32; 2]) {
    if a.animated() {
        a.set(local, v, Interp::EaseInOut);
    } else {
        a.value = v;
    }
}

fn key_with_ease<T: Copy + Interpolate>(a: &mut Animated<T>, t: f64, v: T, interp: Interp, ease: EaseCurve) {
    a.set(t, v, interp);
    if let Some(k) = a.keys.iter_mut().find(|k| (k.time - t).abs() < 1e-6) {
        k.ease = Some(ease);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Layer,
    Curve,
    Align,
    Quick,
    /// A motion-design light: the sprite rim-light tool, applied as a layer
    /// effect. It lives here because a light is a look, not a drawing.
    Light,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Layer, Tab::Curve, Tab::Align, Tab::Quick, Tab::Light];
    pub fn label(self) -> &'static str {
        match self {
            Tab::Layer => "camada",
            Tab::Curve => "curva",
            Tab::Align => "alinhar",
            Tab::Quick => "rápido",
            Tab::Light => "luz",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prop {
    Opacity,
    Position,
    Scale,
    Rotation,
}

impl Prop {
    pub const ALL: [Prop; 4] = [Prop::Opacity, Prop::Position, Prop::Scale, Prop::Rotation];

    pub fn label(self) -> &'static str {
        match self {
            Prop::Opacity => "opacidade",
            Prop::Position => "posição",
            Prop::Scale => "escala",
            Prop::Rotation => "rotação",
        }
    }

    pub fn len_of(self, l: &Layer) -> usize {
        match self {
            Prop::Opacity => l.opacity.keys.len(),
            Prop::Position => l.transform.position.keys.len(),
            Prop::Scale => l.transform.scale.keys.len(),
            Prop::Rotation => l.transform.rotation.keys.len(),
        }
    }

    pub fn time(self, l: &Layer, i: usize) -> Option<f64> {
        match self {
            Prop::Opacity => l.opacity.keys.get(i).map(|k| k.time),
            Prop::Position => l.transform.position.keys.get(i).map(|k| k.time),
            Prop::Scale => l.transform.scale.keys.get(i).map(|k| k.time),
            Prop::Rotation => l.transform.rotation.keys.get(i).map(|k| k.time),
        }
    }

    /// The curve the key actually eases with, including the interpolation
    /// implied by files that predate the curve editor.
    pub fn curve(self, l: &Layer, i: usize) -> EaseCurve {
        match self {
            Prop::Opacity => l.opacity.keys.get(i).map(techne_core::compositor::ease_of),
            Prop::Position => l.transform.position.keys.get(i).map(techne_core::compositor::ease_of),
            Prop::Scale => l.transform.scale.keys.get(i).map(techne_core::compositor::ease_of),
            Prop::Rotation => l.transform.rotation.keys.get(i).map(techne_core::compositor::ease_of),
        }
        .unwrap_or(EaseCurve::EASE_IN_OUT)
    }

    pub fn response(self, l: &Layer, i: usize) -> Option<Response> {        match self {
            Prop::Opacity => l.opacity.keys.get(i).and_then(|k| k.response),
            Prop::Position => l.transform.position.keys.get(i).and_then(|k| k.response),
            Prop::Scale => l.transform.scale.keys.get(i).and_then(|k| k.response),
            Prop::Rotation => l.transform.rotation.keys.get(i).and_then(|k| k.response),
        }
    }

    pub fn set_ease(self, l: &mut Layer, i: usize, e: Option<EaseCurve>) {
        match self {
            Prop::Opacity => {
                if let Some(k) = l.opacity.keys.get_mut(i) { k.ease = e; }
            }
            Prop::Position => {
                if let Some(k) = l.transform.position.keys.get_mut(i) { k.ease = e; }
            }
            Prop::Scale => {
                if let Some(k) = l.transform.scale.keys.get_mut(i) { k.ease = e; }
            }
            Prop::Rotation => {
                if let Some(k) = l.transform.rotation.keys.get_mut(i) { k.ease = e; }
            }
        }
    }

    pub fn set_response(self, l: &mut Layer, i: usize, r: Option<Response>) {
        match self {
            Prop::Opacity => {
                if let Some(k) = l.opacity.keys.get_mut(i) { k.response = r; }
            }
            Prop::Position => {
                if let Some(k) = l.transform.position.keys.get_mut(i) { k.response = r; }
            }
            Prop::Scale => {
                if let Some(k) = l.transform.scale.keys.get_mut(i) { k.response = r; }
            }
            Prop::Rotation => {
                if let Some(k) = l.transform.rotation.keys.get_mut(i) { k.response = r; }
            }
        }
    }

    pub fn set_all_ease(self, l: &mut Layer, e: Option<EaseCurve>) {
        match self {
            Prop::Opacity => l.opacity.keys.iter_mut().for_each(|k| k.ease = e),
            Prop::Position => l.transform.position.keys.iter_mut().for_each(|k| k.ease = e),
            Prop::Scale => l.transform.scale.keys.iter_mut().for_each(|k| k.ease = e),
            Prop::Rotation => l.transform.rotation.keys.iter_mut().for_each(|k| k.ease = e),
        }
    }

    pub fn set_all_response(self, l: &mut Layer, r: Option<Response>) {
        match self {
            Prop::Opacity => l.opacity.keys.iter_mut().for_each(|k| k.response = r),
            Prop::Position => l.transform.position.keys.iter_mut().for_each(|k| k.response = r),
            Prop::Scale => l.transform.scale.keys.iter_mut().for_each(|k| k.response = r),
            Prop::Rotation => l.transform.rotation.keys.iter_mut().for_each(|k| k.response = r),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeySel {
    pub layer: u64,
    pub prop: Prop,
    pub index: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickPreset {
    FadeIn,
    FadeOut,
    Pop,
    Slide,
    Spin,
    Drop,
    Stagger,
    Clear,
}

impl QuickPreset {
    pub const ALL: [QuickPreset; 8] = [QuickPreset::FadeIn, QuickPreset::FadeOut, QuickPreset::Pop, QuickPreset::Slide, QuickPreset::Spin, QuickPreset::Drop, QuickPreset::Stagger, QuickPreset::Clear];
    pub fn label(self) -> &'static str {
        match self {
            QuickPreset::FadeIn => "aparecer",
            QuickPreset::FadeOut => "sumir",
            QuickPreset::Pop => "pipoca",
            QuickPreset::Slide => "deslizar",
            QuickPreset::Spin => "girar",
            QuickPreset::Drop => "cair",
            QuickPreset::Stagger => "escalonar",
            QuickPreset::Clear => "limpar animação",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            QuickPreset::FadeIn => "opacidade 0 → atual, com saída suave",
            QuickPreset::FadeOut => "opacidade atual → 0 no fim da camada",
            QuickPreset::Pop => "escala 40% → atual com volta",
            QuickPreset::Slide => "entra da direção escolhida com volta",
            QuickPreset::Spin => "rotação −90° → atual com volta",
            QuickPreset::Drop => "cai de cima e quica no lugar",
            QuickPreset::Stagger => "escalona o início das camadas",
            QuickPreset::Clear => "apaga as chaves de transform e opacidade",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickDir {
    Below,
    Above,
    Left,
    Right,
}

impl QuickDir {
    pub const ALL: [QuickDir; 4] = [QuickDir::Below, QuickDir::Above, QuickDir::Left, QuickDir::Right];
    pub fn label(self) -> &'static str {
        match self {
            QuickDir::Below => "de baixo",
            QuickDir::Above => "de cima",
            QuickDir::Left => "da esquerda",
            QuickDir::Right => "da direita",
        }
    }
}

impl Cinema {
    fn keys(&self, i: usize) -> Vec<f64> {
        let Some(l) = self.comp.layers.get(i) else { return Vec::new() };
        let mut k = Vec::new();
        for a in [&l.transform.position.keys, &l.transform.scale.keys] {
            k.extend(a.iter().map(|x| x.time));
        }
        k.extend(l.transform.rotation.keys.iter().map(|x| x.time));
        k.extend(l.opacity.keys.iter().map(|x| x.time));
        k.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        k.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        k
    }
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

fn key_button(ui: &mut egui::Ui, a: &mut Animated<f32>, local: f64, p: crate::theme::Palette) -> bool {
    let has = a.key_at(local).is_some();
    let b = if has { crate::kit::quiet(ui, Some(crate::icons::DIAMOND), "chave", p) } else { crate::kit::quiet(ui, Some(crate::icons::DIAMOND), "marcar", p) };
    let mut changed = false;
    if b.clicked() {
        if has {
            a.remove(local);
        } else {
            a.set(local, a.at(local), Interp::EaseInOut);
        }
        changed = true;
    }
    changed
}

fn prop_f32(ui: &mut egui::Ui, label: &str, a: &mut Animated<f32>, local: f64, p: crate::theme::Palette, speed: f64) -> bool {
    let mut v = a.at(local);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).size(11.0).color(p.muted));
        if ui.add(egui::DragValue::new(&mut v).speed(speed)).changed() {
            if a.animated() {
                a.set(local, v, Interp::EaseInOut);
            } else {
                a.value = v;
            }
            changed = true;
        }
        if key_button(ui, a, local, p) {
            changed = true;
        }
        if a.animated() {
            ui.label(egui::RichText::new(format!("{} chaves", a.keys.len())).size(10.0).color(p.faint));
        }
    });
    changed
}

fn prop_vec2(ui: &mut egui::Ui, label: &str, a: &mut Animated<[f32; 2]>, local: f64, p: crate::theme::Palette) -> bool {
    let mut v = a.at(local);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).size(11.0).color(p.muted));
        if ui.add(egui::DragValue::new(&mut v[0]).speed(1.0)).changed() {
            if a.animated() { a.set(local, v, Interp::EaseInOut); } else { a.value = v; }
            changed = true;
        }
        if ui.add(egui::DragValue::new(&mut v[1]).speed(1.0)).changed() {
            if a.animated() { a.set(local, v, Interp::EaseInOut); } else { a.value = v; }
            changed = true;
        }
        let has = a.key_at(local).is_some();
        if crate::kit::quiet(ui, Some(crate::icons::DIAMOND), if has { "chave" } else { "marcar" }, p).clicked() {
            if has { a.remove(local); } else { a.set(local, a.at(local), Interp::EaseInOut); }
            changed = true;
        }
        if a.animated() { ui.label(egui::RichText::new(format!("{} chaves", a.keys.len())).size(10.0).color(p.faint)); }
    });
    changed
}

// ── EaseIt, AlignIt, QuickIt ──────────────────────────────────────────────

fn ease_panel(ui: &mut egui::Ui, c: &mut Cinema, p: crate::theme::Palette) -> bool {
    let Some(i) = c.selected.filter(|i| *i < c.comp.layers.len()) else {
        ui.label(egui::RichText::new("escolha uma camada para editar as curvas").size(11.5).color(p.faint));
        return false;
    };
    let mut layer = c.comp.layers[i].clone();
    let layer_id = layer.id;

    // Open on the first key of the layer, the way EaseIt opens on the key
    // under the playhead: the panel should never be an empty room.
    if c.keysel.map_or(true, |k| k.layer != layer_id) {
        if let Some(prop) = Prop::ALL.into_iter().find(|p| p.len_of(&layer) > 0) {
            c.keysel = Some(KeySel { layer: layer_id, prop, index: 0 });
        }
    }

    ui.label(egui::RichText::new("chaves da camada").font(crate::kit::medium(12.0)).color(p.text));
    ui.add_space(2.0);
    let mut any = false;
    for prop in Prop::ALL {
        let n = prop.len_of(&layer);
        if n == 0 {
            continue;
        }
        any = true;
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(prop.label()).size(10.5).color(p.muted));
            for ki in 0..n {
                let t = prop.time(&layer, ki).unwrap_or(0.0);
                let active = c.keysel == Some(KeySel { layer: layer_id, prop, index: ki });
                if ui.selectable_label(active, egui::RichText::new(format!("{t:.2}")).size(10.0)).on_hover_text(format!("{} em {t:.3}s", prop.label())).clicked() {
                    c.keysel = Some(KeySel { layer: layer_id, prop, index: ki });
                    c.time = (layer.start + t).clamp(0.0, c.comp.duration);
                }
            }
        });
    }
    if !any {
        ui.add_space(4.0);
        ui.label(egui::RichText::new("esta camada não tem chaves. Marque uma no inspector ou use um preset no painel rápido.").size(11.0).color(p.faint));
    }

    let Some(sel) = c.keysel.filter(|k| k.layer == layer_id && k.prop.len_of(&layer) > k.index) else {
        ui.add_space(6.0);
        ui.label(egui::RichText::new("escolha uma chave acima para desenhar a curva dela.").size(11.0).color(p.faint));
        return false;
    };

    ui.add_space(6.0);
    crate::kit::hairline(ui, p);
    let time = sel.prop.time(&layer, sel.index).unwrap_or(0.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("{} · {:.2}s", sel.prop.label(), time)).font(crate::kit::medium(11.5)).color(p.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new("chave de saída").size(9.5).color(p.faint));
        });
    });

    let mut ease_now = sel.prop.curve(&layer, sel.index);
    let mut resp_now = sel.prop.response(&layer, sel.index);
    let mut touched = false;
    touched |= curve_widget(ui, &mut ease_now, resp_now, p);

    ui.add_space(4.0);
    ui.label(egui::RichText::new("presets").size(10.0).color(p.faint));
    ui.horizontal_wrapped(|ui| {
        for preset in PRESETS {
            if crate::kit::chip(ui, None, preset.name, ease_now == preset.curve, p).clicked() {
                ease_now = preset.curve;
                touched = true;
            }
        }
    });
    if ease_now.is_bezier() {
        ui.label(egui::RichText::new("puxe os dois pontos para desenhar a curva").size(9.5).color(p.faint));
    } else if crate::kit::quiet(ui, None, "puxar à mão", p).clicked() {
        ease_now = EaseCurve::EASE_IN_OUT;
        touched = true;
    }

    ui.horizontal_wrapped(|ui| {
        if crate::kit::quiet(ui, Some(crate::icons::COPY), "copiar", p).clicked() {
            c.ease_clip = Some(ease_now);
        }
        if let Some(clip) = c.ease_clip {
            if crate::kit::quiet(ui, None, "colar", p).clicked() {
                ease_now = clip;
                touched = true;
            }
        }
        if crate::kit::quiet(ui, None, "inverter", p).clicked() {
            ease_now = ease_now.reverse();
            touched = true;
        }
    });

    ui.add_space(2.0);
    crate::kit::hairline(ui, p);
    let mut has = resp_now.is_some();
    if ui.checkbox(&mut has, egui::RichText::new("resposta elástica").size(11.5).color(p.text)).changed() {
        resp_now = if has { Some(resp_now.unwrap_or_default()) } else { None };
        touched = true;
    }
    if let Some(r) = resp_now.as_mut() {
        ui.label(egui::RichText::new("a cauda carrega a velocidade de chegada para além da chave.").size(9.5).color(p.faint));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("ease-response").width(88.0).selected_text(r.mode.label()).show_ui(ui, |ui| {
                for m in ResponseMode::ALL {
                    if ui.selectable_label(r.mode == m, m.label()).clicked() {
                        r.mode = m;
                        touched = true;
                    }
                }
            });
            ui.label(egui::RichText::new("força").size(10.0).color(p.faint));
            if ui.add(egui::DragValue::new(&mut r.amount).range(0.0..=100.0).speed(0.5).suffix("%")).changed() {
                touched = true;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("freq").size(10.0).color(p.faint));
            if ui.add(egui::DragValue::new(&mut r.frequency).range(0.1..=12.0).speed(0.02)).changed() {
                touched = true;
            }
            ui.label(egui::RichText::new("decai").size(10.0).color(p.faint));
            if ui.add(egui::DragValue::new(&mut r.decay).range(0.1..=30.0).speed(0.05)).changed() {
                touched = true;
            }
            ui.label(egui::RichText::new("dura").size(10.0).color(p.faint));
            if ui.add(egui::DragValue::new(&mut r.duration).range(0.1..=10.0).speed(0.02).suffix(" s")).on_hover_text("10 s significa sem fim").changed() {
                touched = true;
            }
        });
    }

    if crate::kit::button(ui, None, "aplicar a todas as chaves", p).on_hover_text("desta propriedade, nesta camada").clicked() {
        sel.prop.set_all_ease(&mut layer, Some(ease_now));
        sel.prop.set_all_response(&mut layer, resp_now);
        c.comp.layers[i] = layer;
        return true;
    }

    if touched {
        sel.prop.set_ease(&mut layer, sel.index, Some(ease_now));
        sel.prop.set_response(&mut layer, sel.index, resp_now);
        c.comp.layers[i] = layer;
        return true;
    }
    false
}

/// The curve editor: the bezier under the hand, the response tail beyond the
/// key, and the grid the whole thing lives on.
fn curve_widget(ui: &mut egui::Ui, ease: &mut EaseCurve, response: Option<Response>, p: crate::theme::Palette) -> bool {
    let height = 138.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
    let plot = egui::Rect::from_min_max(rect.min + egui::vec2(10.0, 8.0), rect.max - egui::vec2(10.0, 8.0));
    ui.painter().rect_filled(rect, 6.0, p.bg_secondary);
    let tail = response.map(|r| r.duration.clamp(0.15, 1.0) as f32).unwrap_or(0.0);
    let span = 1.0 + tail;
    let lo_y = -0.7_f32;
    let hi_y = 1.7_f32;
    let map = |x: f32, y: f32| egui::pos2(plot.left() + (x / span).clamp(0.0, 1.0) * plot.width(), plot.bottom() - ((y - lo_y) / (hi_y - lo_y)).clamp(0.0, 1.0) * plot.height());
    let unmap = |pos: egui::Pos2| {
        let x = ((pos.x - plot.left()) / plot.width().max(1.0) * span).clamp(0.0, 1.0);
        let y = lo_y + (1.0 - ((pos.y - plot.top()) / plot.height().max(1.0)).clamp(0.0, 1.0)) * (hi_y - lo_y);
        [x, y.clamp(-2.0, 3.0)]
    };

    // the response's stretch of time, washed so it reads as after the key
    if tail > 0.0 {
        let wash = egui::Rect::from_min_max(map(1.0, hi_y), map(1.0 + tail, lo_y));
        ui.painter().rect_filled(wash, 3.0, crate::theme::veil(p.accent_soft, 0.35));
        ui.painter().text(wash.center_top() + egui::vec2(0.0, 3.0), egui::Align2::CENTER_TOP, "resposta", egui::FontId::proportional(8.0), p.faint);
    }
    for k in 0..=4 {
        let x = k as f32 / 4.0;
        let a = map(x, lo_y);
        let b = map(x, hi_y);
        ui.painter().line_segment([a, b], egui::Stroke::new(0.6_f32, if k == 0 || k == 4 { p.border } else { p.border.linear_multiply(0.6) }));
    }
    for y in [0.0, 0.5, 1.0] {
        let a = map(0.0, y);
        let b = map(span, y);
        ui.painter().line_segment([a, b], egui::Stroke::new(0.7_f32, if y == 0.0 || y == 1.0 { p.border } else { p.border.linear_multiply(0.6) }));
    }
    ui.painter().line_segment([map(0.0, 0.0), map(1.0, 1.0)], egui::Stroke::new(0.6_f32, p.faint.linear_multiply(0.35)));

    let mut changed = false;
    if let EaseCurve::Bezier { x1, y1, x2, y2 } = ease {
        let h1 = map(*x1, *y1);
        let h2 = map(*x2, *y2);
        let start = map(0.0, 0.0);
        let end = map(1.0, 1.0);
        ui.painter().line_segment([start, h1], egui::Stroke::new(0.8_f32, p.faint));
        ui.painter().line_segment([end, h2], egui::Stroke::new(0.8_f32, p.faint));
        let drag = |id: &str, at: egui::Pos2| -> Option<[f32; 2]> {
            let r = ui.interact(egui::Rect::from_center_size(at, egui::vec2(18.0, 18.0)), ui.scope_id().with(id), egui::Sense::drag());
            if r.dragged() || r.clicked() {
                return r.interact_pointer_pos().map(unmap);
            }
            None
        };
        // The closure borrows `ui` mutably; run the two interactions in
        // sequence, then paint.
        let d1 = drag("ease-handle-1", h1);
        let d2 = drag("ease-handle-2", h2);
        if let Some(v) = d1 {
            *x1 = v[0];
            *y1 = v[1];
            changed = true;
        }
        if let Some(v) = d2 {
            *x2 = v[0];
            *y2 = v[1];
            changed = true;
        }
        let h1 = map(*x1, *y1);
        let h2 = map(*x2, *y2);
        let start = map(0.0, 0.0);
        let end = map(1.0, 1.0);
        ui.painter().line_segment([start, h1], egui::Stroke::new(0.8_f32, p.faint));
        ui.painter().line_segment([end, h2], egui::Stroke::new(0.8_f32, p.faint));
        for pt in [h1, h2] {
            ui.painter().circle_filled(pt, 4.0, p.accent_strong);
            ui.painter().circle_stroke(pt, 4.0, egui::Stroke::new(1.0_f32, p.bg));
        }
    }

    // the curve itself, sampled
    let mut pts = Vec::with_capacity(161);
    for k in 0..=160 {
        let x = k as f32 / 160.0;
        pts.push(map(x, ease.eval(x)));
    }
    ui.painter().add(egui::epaint::PathShape::line(pts, egui::Stroke::new(1.7_f32, p.accent_strong)));

    // the tail, drawn at unit velocity
    if let Some(r) = response {
        let mut pts = Vec::with_capacity(97);
        for k in 0..=96 {
            let t = k as f32 / 96.0 * tail.max(0.01);
            let y = 1.0 + (r.wave(t) * r.amount / 100.0).clamp(-0.6, 0.6);
            pts.push(map(1.0 + t, y));
        }
        ui.painter().add(egui::epaint::PathShape::line(pts, egui::Stroke::new(1.2_f32, p.muted)));
    }
    for pt in [map(0.0, 0.0), map(1.0, 1.0)] {
        ui.painter().circle_filled(pt, 2.5, p.text);
    }
    changed
}

fn align_panel(ui: &mut egui::Ui, c: &mut Cinema, root: &Path, p: crate::theme::Palette) -> bool {
    let mut changed = false;
    let idxs = c.selection();
    ui.horizontal(|ui| {
        if crate::kit::chip(ui, None, "composição", !c.align_to_selection, p).clicked() {
            c.align_to_selection = false;
        }
        if crate::kit::chip(ui, None, "seleção", c.align_to_selection, p).clicked() {
            c.align_to_selection = true;
        }
    });
    ui.label(egui::RichText::new(if c.align_to_selection { "alinha pela caixa de todas as camadas escolhidas" } else { "alinha pela composição, descontada a margem" }).size(9.5).color(p.faint));
    ui.add_space(4.0);

    for row in AlignEdge::GRID {
        ui.horizontal(|ui| {
            for edge in row.into_iter().flatten() {
                if align_grid_button(ui, edge, p).clicked() {
                    c.align(edge, root);
                    changed = true;
                }
            }
        });
    }
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("margem").size(10.5).color(p.faint));
        // A UI preference, not a document edit: the next align reads it.
        ui.add(egui::DragValue::new(&mut c.align_margin).range(0.0..=600.0).speed(0.5).suffix(" px"));
    });

    ui.add_space(4.0);
    crate::kit::hairline(ui, p);
    ui.label(egui::RichText::new(format!("{} {} na seleção", idxs.len(), if idxs.len() == 1 { "camada" } else { "camadas" })).size(10.0).color(p.faint));
    ui.horizontal(|ui| {
        if crate::kit::button(ui, Some(crate::icons::ALIGN_JUSTIFY), "distribuir h", p).clicked() {
            c.distribute_axis(true, false, root);
            changed = true;
        }
        if crate::kit::button(ui, Some(crate::icons::LAYOUT_LIST), "distribuir v", p).clicked() {
            c.distribute_axis(false, false, root);
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("vão").size(10.5).color(p.faint));
        if ui.add(egui::DragValue::new(&mut c.align_gap).range(0.0..=400.0).speed(0.5).suffix(" px")).changed() {}
        if crate::kit::quiet(ui, None, "empilhar h", p).clicked() {
            c.stack(true, root);
            changed = true;
        }
        if crate::kit::quiet(ui, None, "empilhar v", p).clicked() {
            c.stack(false, root);
            changed = true;
        }
    });

    ui.add_space(4.0);
    crate::kit::hairline(ui, p);
    ui.horizontal_wrapped(|ui| {
        if crate::kit::quiet(ui, None, "centralizar", p).clicked() {
            c.align(AlignEdge::Center, root);
            changed = true;
        }
        if crate::kit::quiet(ui, None, "mesmo tamanho", p).clicked() {
            c.match_size(root);
            changed = true;
        }
    });
    ui.horizontal_wrapped(|ui| {
        if crate::kit::quiet(ui, Some(crate::icons::FLIP_HORIZONTAL_2), "espelhar h", p).clicked() {
            c.flip(true);
            changed = true;
        }
        if crate::kit::quiet(ui, None, "espelhar v", p).clicked() {
            c.flip(false);
            changed = true;
        }
    });
    ui.add_space(4.0);
    ui.label(egui::RichText::new("arraste camadas na lista com ⌘ para alinhar várias.").size(9.5).color(p.faint));
    changed
}

/// A grid button painted as the thing it does: a frame with a chip on the edge.
fn align_grid_button(ui: &mut egui::Ui, edge: AlignEdge, p: crate::theme::Palette) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(50.0, 34.0), egui::Sense::click());
    if r.hovered() || r.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 5.0, p.bg_hover);
    }
    let frame = egui::Rect::from_center_size(rect.center(), egui::vec2(30.0, 22.0));
    ui.painter().rect_stroke(frame, 2.0, egui::Stroke::new(0.8_f32, p.faint), egui::StrokeKind::Inside);
    let chip = egui::vec2(9.0, 6.0);
    let inset = 3.0;
    let x = match edge {
        AlignEdge::TopLeft | AlignEdge::Left | AlignEdge::BottomLeft => frame.left() + chip.x / 2.0 + inset,
        AlignEdge::Top | AlignEdge::Center | AlignEdge::Bottom | AlignEdge::CenterH | AlignEdge::CenterV => frame.center().x,
        AlignEdge::TopRight | AlignEdge::Right | AlignEdge::BottomRight => frame.right() - chip.x / 2.0 - inset,
    };
    let y = match edge {
        AlignEdge::TopLeft | AlignEdge::Top | AlignEdge::TopRight => frame.top() + chip.y / 2.0 + inset,
        AlignEdge::Left | AlignEdge::Center | AlignEdge::Right | AlignEdge::CenterH | AlignEdge::CenterV => frame.center().y,
        AlignEdge::BottomLeft | AlignEdge::Bottom | AlignEdge::BottomRight => frame.bottom() - chip.y / 2.0 - inset,
    };
    let color = if r.hovered() { p.accent_strong } else { p.muted };
    ui.painter().rect_filled(egui::Rect::from_center_size(egui::pos2(x, y), chip), 1.0, color);
    r.on_hover_text(edge.label())
}

fn quick_panel(ui: &mut egui::Ui, c: &mut Cinema, p: crate::theme::Palette) -> bool {
    let idxs = c.selection();
    let mut changed = false;
    ui.label(egui::RichText::new("presets de movimento").font(crate::kit::medium(12.0)).color(p.text));
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        for preset in QuickPreset::ALL {
            if crate::kit::chip(ui, None, preset.label(), c.quick == preset, p).clicked() {
                c.quick = preset;
            }
        }
    });
    ui.label(egui::RichText::new(c.quick.hint()).size(9.5).color(p.faint));
    ui.add_space(4.0);

    match c.quick {
        QuickPreset::Slide => {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("de").size(10.0).color(p.faint));
                for d in QuickDir::ALL {
                    if crate::kit::chip(ui, None, d.label(), c.quick_dir == d, p).clicked() {
                        c.quick_dir = d;
                    }
                }
            });
        }
        QuickPreset::Stagger => {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("passo").size(10.5).color(p.faint));
                ui.add(egui::DragValue::new(&mut c.quick_step).range(0.0..=5.0).speed(0.005).suffix(" s"));
            });
        }
        _ => {}
    }
    if !matches!(c.quick, QuickPreset::Stagger | QuickPreset::Clear) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("duração").size(10.5).color(p.faint));
            ui.add(egui::DragValue::new(&mut c.quick_dur).range(0.05..=10.0).speed(0.01).suffix(" s"));
        });
    }

    ui.add_space(4.0);
    let verb = if c.quick == QuickPreset::Clear { "limpar" } else { "aplicar" };
    let label = if idxs.is_empty() { verb.to_string() } else { format!("{verb} {} {}", idxs.len(), if idxs.len() == 1 { "camada" } else { "camadas" }) };
    if crate::kit::primary(ui, &label, p).clicked() && !idxs.is_empty() {
        c.apply_quick();
        changed = true;
    }
    ui.add_space(6.0);
    crate::kit::hairline(ui, p);
    crate::kit::section(ui, "tempo", p);
    let mut begin = false;
    let mut end = false;
    ui.horizontal(|ui| {
        if crate::kit::button(ui, None, "início no playhead", p).clicked() {
            begin = true;
        }
        if crate::kit::button(ui, None, "fim no playhead", p).clicked() {
            end = true;
        }
    });
    if begin || end {
        for &i in &idxs {
            let l = &mut c.comp.layers[i];
            if begin {
                l.start = c.time;
            } else {
                l.out_point = (c.time - l.start).max(0.0);
            }
        }
        c.bump();
        changed = true;
    }
    ui.add_space(6.0);
    crate::kit::hairline(ui, p);
    crate::kit::section(ui, "batida", p);
    let total = c.comp.duration;
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new("bpm").size(10.0).color(p.faint));
        ui.add(egui::DragValue::new(&mut c.bpm).range(20.0..=300.0).speed(0.5));
        ui.label(egui::RichText::new("início").size(10.0).color(p.faint));
        ui.add(egui::DragValue::new(&mut c.beat_offset).range(0.0..=total).speed(0.01).suffix(" s"));
    });
    let mut beat = false;
    let mut clear = false;
    ui.horizontal_wrapped(|ui| {
        if crate::kit::quiet(ui, None, "marcar batidas", p).clicked() {
            beat = true;
        }
        if crate::kit::quiet(ui, None, "limpar", p).clicked() {
            clear = true;
        }
        if crate::kit::chip(ui, None, "ímã", c.snap_beats, p).clicked() {
            c.snap_beats = !c.snap_beats;
        }
        ui.label(egui::RichText::new(format!("{} marcas", c.comp.markers.len())).size(9.5).color(p.faint));
    });
    if beat {
        c.make_beats();
        changed = true;
    }
    if clear {
        c.comp.markers.clear();
        c.bump();
        changed = true;
    }
    ui.label(egui::RichText::new("com o ímã, clicar na régua encosta na batida mais próxima.").size(9.5).color(p.faint));

    ui.add_space(4.0);
    ui.label(egui::RichText::new("para uma entrada limpa: escolha a camada, marque as chaves no inspector e abra a curva.").size(9.5).color(p.faint));
    changed
}

impl App {
    pub(crate) fn cinema_ui(&mut self, st: &mut Studio, ui: &mut egui::Ui) -> bool {
        let p = self.palette;
        let act = header(self, st, ui, "cinema studio", "composição, keyframes, motion design");
        if act.back {
            if let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) {
                st.cinema.save(&root);
            }
            st.kind = crate::studios::Kind::Home;
            return true;
        }
        if act.notes {
            if let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) {
                st.cinema.save(&root);
            }
            return false;
        }
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else { return true };
        st.cinema.poll_export(&root);
        st.cinema.sync_multi();
        if st.cinema.export.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(400));
        }
        if st.cinema.playing {
            let dt = st.cinema.tick.elapsed().as_secs_f64();
            st.cinema.tick = Instant::now();
            st.cinema.time += dt;
            if st.cinema.time >= st.cinema.comp.duration {
                st.cinema.time = 0.0;
            }
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        st.cinema.ensure_preview(ui.ctx(), &root);

        let mut save = false;
        let mut export = false;
        let mut import = false;
        let mut native_save = false;
        let mut native_open = false;
        let mut ecproj_out = false;
        let mut open_project: Option<String> = None;
        let project_list = st.cinema.projects.clone();

        // The menu line: the shape of the compositors we follow, in the
        // house's quiet voice. The composition bar below carries the values.
        let mut menu_add: Option<LayerKind> = None;
        let mut menu_effect: Option<Effect> = None;
        let mut duplicate = false;
        let mut delete_layer = false;
        ui.horizontal(|ui| {
            ui.add_space(2.0);
            crate::studios::chrome::menu(ui, "arquivo", p, |ui| {
                if crate::kit::menu_item(ui, crate::icons::UPLOAD, "importar .ecproj (EffectCraft)", p) { import = true; ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::EXTERNAL_LINK, "exportar .ecproj (EffectCraft)", p) { ecproj_out = true; ui.close(); }
                crate::kit::menu_sep(ui, p);
                if crate::kit::menu_item(ui, crate::icons::FOLDER_OPEN, "abrir .tcinema", p) { native_open = true; ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::SAVE, "salvar .tcinema", p) { native_save = true; ui.close(); }
                if st.cinema.rel.is_some() {
                    crate::kit::menu_sep(ui, p);
                    if crate::kit::menu_item(ui, crate::icons::SAVE, "salvar composição", p) { save = true; ui.close(); }
                }
                if !project_list.is_empty() {
                    crate::kit::menu_sep(ui, p);
                    for rel in &project_list {
                        let name = rel.rsplit('/').next().unwrap_or(rel);
                        if ui.selectable_label(st.cinema.rel.as_deref() == Some(rel.as_str()), name).clicked() {
                            open_project = Some(rel.clone());
                            ui.close();
                        }
                    }
                }
            });
            crate::studios::chrome::menu(ui, "camada", p, |ui| {
                if crate::kit::menu_item(ui, crate::icons::TYPE, "texto", p) { menu_add = Some(LayerKind::Text { text: TextSpec::default() }); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::SQUARE, "sólido", p) { menu_add = Some(LayerKind::Solid { color: [0.1, 0.1, 0.12] }); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::PENTAGON, "forma", p) { menu_add = Some(LayerKind::Shape { shape: ShapeSpec::default() }); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::IMAGE, "imagem…", p) {
                    if let Some(f) = rfd::FileDialog::new().add_filter("imagens", &["png", "jpg", "jpeg", "webp", "gif"]).pick_file() {
                        menu_add = Some(LayerKind::Image { path: f.to_string_lossy().into_owned() });
                    }
                    ui.close();
                }
                if crate::kit::menu_item(ui, crate::icons::FILM, "vídeo…", p) {
                    if let Some(f) = rfd::FileDialog::new().add_filter("vídeos", &["mp4", "mov", "mkv", "webm", "m4v"]).pick_file() {
                        menu_add = Some(LayerKind::Video { path: f.to_string_lossy().into_owned() });
                    }
                    ui.close();
                }
                crate::kit::menu_sep(ui, p);
                if crate::kit::menu_item(ui, crate::icons::COPY, "duplicar camada", p) { duplicate = true; ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::TRASH_2, "apagar camada", p) { delete_layer = true; ui.close(); }
            });
            crate::studios::chrome::menu(ui, "efeito", p, |ui| {
                if crate::kit::menu_item(ui, crate::icons::DROPLET, "blur", p) { menu_effect = Some(Effect::Blur { radius: 8.0 }); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::SPARKLES, "glow", p) { menu_effect = Some(Effect::Glow { radius: 20.0, intensity: 0.8, color: [1.0, 1.0, 1.0, 1.0] }); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::SQUARE, "sombra", p) { menu_effect = Some(Effect::Shadow { radius: 12.0, dx: 8.0, dy: 10.0, color: [0.0, 0.0, 0.0, 0.7] }); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::SUN, "rim light", p) { menu_effect = Some(Effect::RimLight { settings: techne_core::sprite_light::Settings::default() }); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::FILTER, "retícula", p) { menu_effect = Some(Effect::Halftone { settings: techne_core::halftone::Halftone::default() }); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::FILTER, "bordas rasgadas", p) { menu_effect = Some(Effect::TornEdges { settings: techne_core::halftone::TornEdges::default() }); ui.close(); }
            });
            crate::studios::chrome::menu(ui, "motion", p, |ui| {
                if crate::kit::menu_item(ui, crate::icons::SPLINE, "curva e resposta (EaseIt)", p) { st.cinema.tab = Tab::Curve; ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::ALIGN_CENTER, "alinhar e distribuir (AlignIt)", p) { st.cinema.tab = Tab::Align; ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::SPARKLES, "presets rápidos (QuickIt)", p) { st.cinema.tab = Tab::Quick; ui.close(); }
                crate::kit::menu_sep(ui, p);
                if crate::kit::menu_item(ui, crate::icons::ALIGN_CENTER, "centralizar na composição", p) { st.cinema.align(AlignEdge::Center, &root); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::LAYOUT_TEMPLATE, "mesmo tamanho", p) { st.cinema.match_size(&root); ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::FLIP_HORIZONTAL_2, "espelhar na horizontal", p) { st.cinema.flip(true); ui.close(); }
            });
            crate::studios::chrome::menu(ui, "ver", p, |ui| {
                if crate::kit::menu_check(ui, st.cinema.safe, "área segura", p) { st.cinema.safe = !st.cinema.safe; ui.close(); }
                crate::kit::menu_sep(ui, p);
                if crate::kit::menu_item(ui, crate::icons::MAXIMIZE, "ajustar à janela", p) { st.cinema.zoom = 1.0; ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::ZOOM_IN, "50%", p) { st.cinema.zoom = 0.5; ui.close(); }
                if crate::kit::menu_item(ui, crate::icons::ZOOM_IN, "100%", p) { st.cinema.zoom = 1.0; ui.close(); }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                if crate::kit::primary_icon(ui, crate::icons::DOWNLOAD, if st.cinema.export.is_some() { "exportando…" } else { "exportar MP4" }, p).clicked() && st.cinema.export.is_none() {
                    export = true;
                }
                if crate::kit::quiet(ui, Some(crate::icons::DOWNLOAD), "baixar", p).on_hover_text("Baixar vídeo/áudio da internet").clicked() {
                    st.cinema.downloads.open_video();
                }
                if st.cinema.rel.is_some() {
                    ui.label(egui::RichText::new(format!("{}×{} · {} fps", st.cinema.comp.width, st.cinema.comp.height, st.cinema.comp.fps)).size(10.0).color(p.faint));
                }
            });
        });
        crate::kit::hairline(ui, p);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            if st.cinema.rel.is_some() {
                let mut name = st.cinema.comp.name.clone();
                if ui.add(egui::TextEdit::singleline(&mut name).desired_width(150.0)).changed() {
                    st.cinema.comp.name = name;
                    st.cinema.bump();
                }
                let mut w = st.cinema.comp.width as i32;
                if ui.add(egui::DragValue::new(&mut w).range(16..=7680).prefix("w ")).changed() {
                    st.cinema.comp.width = w as u32;
                    st.cinema.bump();
                    st.cinema.cache.clear();
                }
                let mut h = st.cinema.comp.height as i32;
                if ui.add(egui::DragValue::new(&mut h).range(16..=4320).prefix("h ")).changed() {
                    st.cinema.comp.height = h as u32;
                    st.cinema.bump();
                    st.cinema.cache.clear();
                }
                let mut fps = st.cinema.comp.fps;
                if ui.add(egui::DragValue::new(&mut fps).range(1.0..=120.0).suffix(" fps")).changed() {
                    st.cinema.comp.fps = fps;
                    st.cinema.bump();
                }
                let mut dur = st.cinema.comp.duration;
                if ui.add(egui::DragValue::new(&mut dur).range(0.2..=3600.0).suffix(" s")).changed() {
                    st.cinema.comp.duration = dur;
                    st.cinema.bump();
                }
                if crate::kit::quiet(ui, Some(crate::icons::SAVE), "salvar", p).clicked() {
                    save = true;
                }
            } else {
                ui.label(egui::RichText::new("nenhuma composição aberta").size(12.0).color(p.faint));
                ui.add(egui::TextEdit::singleline(&mut st.cinema.new_name).hint_text("nome da composição").desired_width(180.0));
                if crate::kit::primary(ui, "nova composição", p).clicked() {
                    let name = st.cinema.new_name.clone();
                    st.cinema.create(&root, &name);
                    st.cinema.new_name.clear();
                }
                if !st.cinema.projects.is_empty() {
                    egui::ComboBox::from_id_salt("cinema-open").width(220.0).selected_text("abrir filme").show_ui(ui, |ui| {
                        for rel in &project_list {
                            let name = rel.rsplit('/').next().unwrap_or(rel);
                            if ui.selectable_label(false, name).clicked() {
                                open_project = Some(rel.clone());
                            }
                        }
                    });
                }
            }
        });
        if let Some(k) = menu_add {
            st.cinema.add_menu_layer(k);
        }
        if let Some(e) = menu_effect {
            if let Some(i) = st.cinema.selected {
                if let Some(l) = st.cinema.comp.layers.get_mut(i) {
                    l.effects.push(e);
                    st.cinema.bump();
                }
            }
        }
        if duplicate { st.cinema.duplicate_layer(); }
        if delete_layer {
            if let Some(i) = st.cinema.selected {
                if i < st.cinema.comp.layers.len() {
                    st.cinema.comp.layers.remove(i);
                    st.cinema.selected = if st.cinema.comp.layers.is_empty() { None } else { Some(i.min(st.cinema.comp.layers.len() - 1)) };
                    st.cinema.bump();
                }
            }
        }
        if native_save {
            let content = serde_json::to_value(&st.cinema.comp).unwrap_or_default();
            let mut pkg = Package::new(Kind::Cinema, &st.cinema.comp.name, content);
            if let Some(rel) = &st.cinema.rel { pkg = pkg.with_source(rel); }
            let rel = format!("Filmes/{}.tcinema", techne_core::techne::slug(&st.cinema.comp.name));
            match pkg.save(&root.join(&rel)) {
                Ok(()) => { st.cinema.rel = Some(Comp::rel(&st.cinema.comp.name)); st.cinema.status = Some(format!("Salvo em {rel}")); st.cinema.dirty = false; }
                Err(e) => st.cinema.error = Some(e),
            }
        }
        if native_open {
            if let Some(path) = rfd::FileDialog::new().add_filter("Techne cinema", &["tcinema"]).pick_file() {
                let rel = path.strip_prefix(&root).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| path.to_string_lossy().into_owned());
                st.cinema.open(&root, &rel);
            }
        }
        if ecproj_out {
            let rel = format!("Filmes/{}.ecproj", techne_core::techne::slug(&st.cinema.comp.name));
            match std::fs::write(root.join(&rel), serde_json::to_vec_pretty(&st.cinema.comp.to_ecproj()).unwrap_or_default()) {
                Ok(()) => st.cinema.status = Some(format!("EffectCraft: {rel}")),
                Err(e) => st.cinema.error = Some(e.to_string()),
            }
        }
        if let Some(rel) = open_project.clone() {
            st.cinema.open(&root, &rel);
        }
        if save {
            st.cinema.save(&root);
            st.cinema.status = Some("Composição salva.".into());
        }
        if import {
            if let Some(path) = rfd::FileDialog::new().add_filter("EffectCraft", &["ecproj"]).pick_file() {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    match techne_core::compositor::from_ecproj(&text) {
                        Ok(c) => {
                            st.cinema.comp = c;
                            st.cinema.rel = Some(Comp::rel(&st.cinema.comp.name));
                            st.cinema.selected = st.cinema.comp.layers.len().checked_sub(1);
                            st.cinema.multi = st.cinema.comp.layers.last().map(|l| vec![l.id]).unwrap_or_default();
                            st.cinema.keysel = None;
                            st.cinema.time = 0.0;
                            st.cinema.dirty = true;
                            st.cinema.cache.clear();
                            st.cinema.revision += 1;
                            st.cinema.preview = None;
                            st.cinema.status = Some(format!("Importado de {}", path.display()));
                        }
                        Err(e) => st.cinema.error = Some(e),
                    }
                }
            }
        }
        if export {
            st.cinema.save(&root);
            if let Some(rel) = st.cinema.rel.clone() {
                let comp = st.cinema.comp.clone();
                let out_rel = Comp::export_rel(&rel);
                let out = root.join(&out_rel);
                let root2 = root.clone();
                let (tx, rx) = mpsc::channel();
                st.cinema.export = Some(rx);
                st.cinema.status = Some("Renderizando o MP4…".into());
                std::thread::spawn(move || {
                    let _ = tx.send(comp.export(&root2, &rel, &out));
                });
            }
        }
        let downloaded = st.cinema.downloads.ui(ui.ctx(), &root, p);
        if !downloaded.is_empty() {
            if let Some(v) = self.vault.as_mut() { v.rescan(); }
            st.cinema.refresh(&root);
            let mut inside = false;
            for path in downloaded {
                if let Ok(rel) = path.strip_prefix(&root) {
                    inside = true;
                    let rel = rel.to_string_lossy().replace('\\', "/");
                    st.cinema.busy_add(&rel);
                }
            }
            st.cinema.status = Some(if inside {
                "Vídeo baixado e posto na mídia do cofre.".into()
            } else {
                "Vídeo baixado para a pasta escolhida.".into()
            });
        }
        if let Some(e) = &st.cinema.error {
            ui.label(egui::RichText::new(e).size(11.5).color(p.error));
        }
        if let Some(s) = &st.cinema.status {
            ui.label(egui::RichText::new(s).size(11.5).color(p.muted));
        }
        crate::kit::hairline(ui, p);
        if st.cinema.rel.is_none() {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.18);
                ui.label(crate::kit::icon(crate::icons::CLAPPERBOARD, 34.0).color(p.faint));
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Uma composição é uma pilha de camadas").font(crate::kit::medium(17.0)).color(p.text));
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Texto, sólidos, formas, imagens e vídeos com transform, opacidade, keyframes e efeitos.\nImporte um .ecproj do EffectCraft ou comece uma composição nova.").size(12.5).color(p.muted));
            });
            return true;
        }

        // transport
        let total = st.cinema.comp.duration;
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            if crate::kit::icon_button(ui, if st.cinema.playing { crate::icons::PAUSE } else { crate::icons::PLAY }, "tocar", st.cinema.playing, p).clicked() {
                st.cinema.playing = !st.cinema.playing;
                st.cinema.tick = Instant::now();
            }
            if crate::kit::icon_button(ui, crate::icons::SKIP_BACK, "início", false, p).clicked() {
                st.cinema.time = 0.0;
                st.cinema.playing = false;
            }
            let mut t = st.cinema.time;
            if ui.add(egui::Slider::new(&mut t, 0.0..=total.max(0.01)).show_value(false)).changed() {
                st.cinema.time = t;
                st.cinema.playing = false;
            }
            ui.label(egui::RichText::new(format!("{:02}:{:05.2} / {:02}:{:05.2}", (st.cinema.time / 60.0) as i64, st.cinema.time % 60.0, (total / 60.0) as i64, total % 60.0)).monospace().size(11.5).color(p.muted));
            ui.label(egui::RichText::new(format!("{} camadas", st.cinema.comp.layers.len())).size(11.0).color(p.faint));
        });

        let full = ui.available_rect_before_wrap();
        let timeline_h = 178.0;
        let body = egui::Rect::from_min_max(full.min, egui::pos2(full.max.x, (full.max.y - timeline_h).max(full.min.y + 90.0)));
        let rail_w = 34.0;
        let rail = egui::Rect::from_min_max(body.min, egui::pos2(body.min.x + rail_w, body.max.y));
        let left_w = 200.0;
        let right_w = 300.0;
        let left = egui::Rect::from_min_max(egui::pos2(rail.max.x, body.min.y), egui::pos2(rail.max.x + left_w, body.max.y));
        let right = egui::Rect::from_min_max(egui::pos2(body.max.x - right_w, body.min.y), body.max);
        let centre = egui::Rect::from_min_max(egui::pos2(left.max.x + 8.0, body.min.y), egui::pos2(right.min.x - 8.0, body.max.y));
        ui.painter().vline(rail.max.x + 3.0, body.y_range(), egui::Stroke::new(1.0_f32, p.border));
        let mut rail_click = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(rail), |ui| {
            rail_click = crate::studios::chrome::tool_rail(ui, &[
                (crate::icons::MOUSE_POINTER_2, "selecionar"),
                (crate::icons::TYPE, "texto"),
                (crate::icons::SQUARE, "sólido"),
                (crate::icons::PENTAGON, "forma"),
                (crate::icons::IMAGE, "imagem"),
                (crate::icons::FILM, "vídeo"),
                (crate::icons::HAND, "mão"),
                (crate::icons::ZOOM_IN, "zoom"),
            ], None, p);
        });
        if let Some(i) = rail_click {
            match i {
                1 => st.cinema.add_menu_layer(LayerKind::Text { text: TextSpec::default() }),
                2 => st.cinema.add_menu_layer(LayerKind::Solid { color: [0.1, 0.1, 0.12] }),
                3 => st.cinema.add_menu_layer(LayerKind::Shape { shape: ShapeSpec::default() }),
                4 => {
                    if let Some(f) = rfd::FileDialog::new().add_filter("imagens", &["png", "jpg", "jpeg", "webp", "gif"]).pick_file() {
                        st.cinema.add_menu_layer(LayerKind::Image { path: f.to_string_lossy().into_owned() });
                    }
                }
                5 => {
                    if let Some(f) = rfd::FileDialog::new().add_filter("vídeos", &["mp4", "mov", "mkv", "webm", "m4v"]).pick_file() {
                        st.cinema.add_menu_layer(LayerKind::Video { path: f.to_string_lossy().into_owned() });
                    }
                }
                7 => st.cinema.zoom = 1.0,
                _ => {}
            }
        }
        ui.painter().vline(right.min.x - 3.0, body.y_range(), egui::Stroke::new(1.0_f32, p.border));

        // layers
        let mut select: Option<(usize, bool)> = None;
        let mut add: Option<LayerKind> = None;
        let mut remove = None;
        let mut move_to = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(left.shrink2(egui::vec2(4.0, 6.0))), |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("projeto").font(crate::kit::medium(12.0)).color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::kit::quiet(ui, Some(crate::icons::PLUS), "nova", p).clicked() { st.cinema.rel = None; st.cinema.comp = Comp::default(); st.cinema.selected = None; }
                });
            });
            egui::ScrollArea::vertical().id_salt("cinema-project").max_height(128.0).show(ui, |ui| {
                for rel in &project_list {
                    let name = rel.rsplit('/').next().unwrap_or(rel).trim_end_matches(".comp.json").trim_end_matches(".ecproj").trim_end_matches(".tcinema");
                    let sel = st.cinema.rel.as_deref() == Some(rel.as_str());
                    if crate::kit::Row::new(name).icon(crate::icons::FILM).selected(sel).show(ui, p).clicked() {
                        open_project = Some(rel.clone());
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("camadas").font(crate::kit::medium(12.0)).color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("cinema-add").width(74.0).selected_text("+ camada").show_ui(ui, |ui| {
                        if ui.selectable_label(false, "texto").clicked() { add = Some(LayerKind::Text { text: TextSpec::default() }); }
                        if ui.selectable_label(false, "sólido").clicked() { add = Some(LayerKind::Solid { color: [0.1, 0.1, 0.12] }); }
                        if ui.selectable_label(false, "forma").clicked() { add = Some(LayerKind::Shape { shape: ShapeSpec::default() }); }
                        if ui.selectable_label(false, "imagem…").clicked() {
                            if let Some(f) = rfd::FileDialog::new().add_filter("imagens", &["png", "jpg", "jpeg", "webp", "gif"]).pick_file() {
                                add = Some(LayerKind::Image { path: f.to_string_lossy().into_owned() });
                            }
                        }
                        if ui.selectable_label(false, "vídeo…").clicked() {
                            if let Some(f) = rfd::FileDialog::new().add_filter("vídeos", &["mp4", "mov", "mkv", "webm", "m4v"]).pick_file() {
                                add = Some(LayerKind::Video { path: f.to_string_lossy().into_owned() });
                            }
                        }
                    });
                });
            });
            let mut toggles: Vec<usize> = Vec::new();
            egui::ScrollArea::vertical().id_salt("cinema-layers").auto_shrink([false, false]).show(ui, |ui| {
                let n = st.cinema.comp.layers.len();
                for i in (0..n).rev() {
                    let l = &st.cinema.comp.layers[i];
                    let sel = st.cinema.multi.contains(&l.id);
                    let kind = l.kind.as_ref().map(LayerKind::label).unwrap_or("?");
                    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::click());
                    if !ui.is_rect_visible(rect) { continue; }
                    if sel {
                        ui.painter().rect_filled(rect, 3.0, p.accent_soft);
                        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(2.0, rect.height())), 1.0, p.accent_strong);
                    } else if r.hovered() {
                        ui.painter().rect_filled(rect, 3.0, p.bg_hover);
                    }
                    let eye = egui::Rect::from_center_size(egui::pos2(rect.right() - 11.0, rect.center().y), egui::vec2(20.0, 20.0));
                    let er = ui.interact(eye, egui::Id::new(("cinema-eye", l.id)), egui::Sense::click());
                    ui.painter().text(eye.center(), egui::Align2::CENTER_CENTER, if l.enabled { crate::icons::EYE } else { crate::icons::EYE_OFF }, crate::kit::icon_font(11.0), if l.enabled { p.muted } else { p.faint });
                    if er.clicked() { toggles.push(i); }
                    ui.painter().text(egui::pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, &l.name, egui::FontId::proportional(11.0), if l.enabled { p.text } else { p.faint });
                    ui.painter().text(egui::pos2(rect.right() - 24.0, rect.center().y), egui::Align2::RIGHT_CENTER, kind, egui::FontId::proportional(9.0), p.faint);
                    if r.clicked() {
                        let mods = ui.input(|i| i.modifiers);
                        select = Some((i, mods.command || mods.shift));
                    }
                    if r.double_clicked() { st.cinema.time = l.start; }
                }
            });
            if !toggles.is_empty() {
                for i in toggles {
                    if let Some(l) = st.cinema.comp.layers.get_mut(i) { l.enabled = !l.enabled; }
                }
                st.cinema.bump();
            }
            ui.separator();
            if let Some(i) = st.cinema.selected {
                ui.horizontal(|ui| {
                    if crate::kit::quiet(ui, Some(crate::icons::ARROW_UP), "subir", p).clicked() && i + 1 < st.cinema.comp.layers.len() {
                        move_to = Some((i, i + 1));
                    }
                    if crate::kit::quiet(ui, Some(crate::icons::ARROW_DOWN), "descer", p).clicked() && i > 0 {
                        move_to = Some((i, i - 1));
                    }
                    if crate::kit::quiet(ui, Some(crate::icons::TRASH_2), "apagar", p).clicked() {
                        remove = Some(i);
                    }
                });
            }
        });
        if let Some((i, add_to_selection)) = select {
            st.cinema.selected = Some(i);
            if let Some(l) = st.cinema.comp.layers.get(i) {
                let id = l.id;
                if add_to_selection {
                    if let Some(pos) = st.cinema.multi.iter().position(|x| *x == id) {
                        if st.cinema.multi.len() > 1 {
                            st.cinema.multi.remove(pos);
                        }
                    } else {
                        st.cinema.multi.push(id);
                    }
                } else {
                    st.cinema.multi = vec![id];
                }
            }
        }
        if let Some(k) = add {
            let i = st.cinema.comp.add(k);
            if let Some(l) = st.cinema.comp.layers.get_mut(i) {
                l.transform.position = Animated::new([st.cinema.comp.width as f32 / 2.0, st.cinema.comp.height as f32 / 2.0]);
                l.name = format!("{} {}", l.kind.as_ref().map(LayerKind::label).unwrap_or("camada"), i + 1);
            }
            st.cinema.selected = Some(i);
            st.cinema.multi = st.cinema.comp.layers.get(i).map(|l| vec![l.id]).unwrap_or_default();
            st.cinema.bump();
        }
        if let Some((a, b)) = move_to {
            st.cinema.comp.layers.swap(a, b);
            st.cinema.selected = Some(b);
            st.cinema.bump();
        }
        if let Some(i) = remove {
            if i < st.cinema.comp.layers.len() {
                let id = st.cinema.comp.layers[i].id;
                st.cinema.comp.layers.remove(i);
                st.cinema.multi.retain(|x| *x != id);
                st.cinema.selected = if st.cinema.comp.layers.is_empty() { None } else { Some(i.min(st.cinema.comp.layers.len() - 1)) };
                st.cinema.sync_multi();
                st.cinema.bump();
            }
        }

        // viewer: a quiet viewer bar, the picture, the safe guides
        let vbar = egui::Rect::from_min_max(centre.min, egui::pos2(centre.max.x, centre.min.y + 22.0));
        let picture = egui::Rect::from_min_max(egui::pos2(centre.min.x, vbar.max.y + 2.0), centre.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(vbar.shrink2(egui::vec2(2.0, 2.0))), |ui| {
            ui.horizontal(|ui| {
                if crate::kit::icon_button_sized(ui, crate::icons::MINUS, "diminuir", false, p, 20.0, 11.0).clicked() {
                    st.cinema.zoom = (st.cinema.zoom / 1.25).clamp(0.1, 6.0);
                }
                let ratio = st.cinema.comp.width as f32 / st.cinema.comp.height.max(1) as f32;
                let mut w = centre.width().min(centre.height() * ratio);
                let mut h = w / ratio;
                if h > centre.height() { h = centre.height(); w = h * ratio; }
                let pct = (w * st.cinema.zoom / st.cinema.comp.width.max(1) as f32 * 100.0).round();
                ui.label(egui::RichText::new(format!("{pct:.0}%")).monospace().size(10.0).color(p.muted));
                if crate::kit::icon_button_sized(ui, crate::icons::PLUS, "aumentar", false, p, 20.0, 11.0).clicked() {
                    st.cinema.zoom = (st.cinema.zoom * 1.25).clamp(0.1, 6.0);
                }
                if crate::kit::quiet(ui, Some(crate::icons::MAXIMIZE), "ajustar", p).clicked() {
                    st.cinema.zoom = 1.0;
                }
                if crate::kit::chip(ui, Some(crate::icons::FRAME), "seguro", st.cinema.safe, p).clicked() {
                    st.cinema.safe = !st.cinema.safe;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("{}×{}", st.cinema.comp.width, st.cinema.comp.height)).monospace().size(9.5).color(p.faint));
                });
            });
        });
        ui.painter().hline(vbar.x_range(), vbar.bottom(), egui::Stroke::new(1.0_f32, p.border));
        ui.scope_builder(egui::UiBuilder::new().max_rect(picture), |ui| {
            let avail = ui.available_size();
            let ratio = st.cinema.comp.width as f32 / st.cinema.comp.height.max(1) as f32;
            let mut w = avail.x.min(avail.y * ratio);
            let mut h = w / ratio;
            if h > avail.y { h = avail.y; w = h * ratio; }
            let (rect, _) = ui.allocate_exact_size(egui::vec2(avail.x, avail.y.max(10.0)), egui::Sense::hover());
            let z = st.cinema.zoom.clamp(0.1, 6.0);
            let r = egui::Rect::from_center_size(rect.center(), egui::vec2(w * z, h * z));
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(r.expand(3.0), 5.0, p.bg_secondary);
            painter.rect_filled(r, 2.0, egui::Color32::from_rgb(0x0e, 0x0e, 0x12));
            painter.rect_stroke(r, 1.0, egui::Stroke::new(1.0_f32, p.border_strong), egui::StrokeKind::Inside);
            if let Some((_, _, tex)) = &st.cinema.preview {
                let k = (r.width() / tex.size_vec2().x).min(r.height() / tex.size_vec2().y);
                let dst = egui::Rect::from_center_size(r.center(), tex.size_vec2() * k);
                painter.add(egui::epaint::RectShape::filled(dst, 0.0, egui::Color32::WHITE).with_texture(tex.id(), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))));
            } else {
                painter.text(r.center(), egui::Align2::CENTER_CENTER, "sem quadro", egui::FontId::proportional(12.0), p.faint);
            }
            if st.cinema.safe {
                let action = egui::Rect::from_center_size(r.center(), r.size() * 0.9);
                let title = egui::Rect::from_center_size(r.center(), r.size() * 0.8);
                painter.rect_stroke(action, 0.0, egui::Stroke::new(0.8_f32, p.accent_soft), egui::StrokeKind::Inside);
                painter.rect_stroke(title, 0.0, egui::Stroke::new(0.7_f32, p.faint), egui::StrokeKind::Inside);
            }
        });

        // properties
        let mut changed = false;
        // The tool dock of EDITKIT, as four tabs on the inspector.
        let tabs_h = 26.0;
        let tabbar = egui::Rect::from_min_max(right.min, egui::pos2(right.max.x, right.min.y + tabs_h));
        ui.scope_builder(egui::UiBuilder::new().max_rect(tabbar.shrink2(egui::vec2(4.0, 1.0))), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                for tab in Tab::ALL {
                    if crate::kit::chip(ui, None, tab.label(), st.cinema.tab == tab, p).clicked() {
                        st.cinema.tab = tab;
                    }
                }
            });
        });
        let right_body = egui::Rect::from_min_max(egui::pos2(right.min.x, tabbar.max.y + 2.0), right.max);
        if st.cinema.tab == Tab::Layer {
        ui.scope_builder(egui::UiBuilder::new().max_rect(right_body.shrink2(egui::vec2(4.0, 6.0))), |ui| {
            egui::ScrollArea::vertical().id_salt("cinema-props").auto_shrink([false, false]).show(ui, |ui| {
                let Some(i) = st.cinema.selected else {
                    ui.label(egui::RichText::new("escolha uma camada").size(11.5).color(p.faint));
                    return;
                };
                let Some(mut layer) = st.cinema.comp.layers.get(i).cloned() else { return };
                let local = st.cinema.time - layer.start;
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("camada").font(crate::kit::medium(12.0)).color(p.text));
                    if crate::kit::quiet(ui, Some(crate::icons::EYE), if layer.enabled { "visível" } else { "oculta" }, p).clicked() {
                        layer.enabled = !layer.enabled;
                        changed = true;
                    }
                });
                if ui.add(egui::TextEdit::singleline(&mut layer.name).desired_width(f32::INFINITY)).changed() { changed = true; }
                egui::ComboBox::from_id_salt("cinema-blend").width(180.0).selected_text(format!("{:?}", layer.blend)).show_ui(ui, |ui| {
                    for b in [Blend::Normal, Blend::Add, Blend::Screen, Blend::Multiply, Blend::Overlay] {
                        if ui.selectable_label(layer.blend == b, format!("{b:?}")).clicked() { layer.blend = b; changed = true; }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("entra").size(10.5).color(p.faint));
                    if ui.add(egui::DragValue::new(&mut layer.start).speed(0.02).suffix(" s")).changed() { changed = true; }
                    ui.label(egui::RichText::new("sai").size(10.5).color(p.faint));
                    if ui.add(egui::DragValue::new(&mut layer.out_point).speed(0.02).suffix(" s")).changed() { changed = true; }
                });
                ui.add_space(4.0);
                if prop_f32(ui, "opacidade", &mut layer.opacity, local, p, 0.5) { changed = true; }
                if prop_vec2(ui, "posição", &mut layer.transform.position, local, p) { changed = true; }
                if prop_vec2(ui, "escala", &mut layer.transform.scale, local, p) { changed = true; }
                if prop_f32(ui, "rotação", &mut layer.transform.rotation, local, p, 0.2) { changed = true; }
                ui.add_space(4.0);
                match layer.kind.as_mut() {
                    Some(LayerKind::Text { text }) => {
                        crate::kit::section(ui, "texto", p);
                        if ui.add(egui::TextEdit::multiline(&mut text.text).desired_rows(2).desired_width(f32::INFINITY)).changed() { changed = true; }
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("corpo").size(10.5).color(p.faint));
                            if ui.add(egui::DragValue::new(&mut text.size).range(4.0..=600.0).suffix(" px")).changed() { changed = true; }
                            egui::ComboBox::from_id_salt("cinema-font").width(90.0).selected_text(format!("{:?}", text.font)).show_ui(ui, |ui| {
                                for f in [FontFace::Regular, FontFace::Medium, FontFace::Bold, FontFace::Italic] {
                                    if ui.selectable_label(text.font == f, format!("{f:?}")).clicked() { text.font = f; changed = true; }
                                }
                            });
                        });
                        if color_edit(ui, &mut text.fill) { changed = true; }
                    }
                    Some(LayerKind::Solid { color }) => {
                        crate::kit::section(ui, "sólido", p);
                        let mut c = [color[0], color[1], color[2], 1.0];
                        if color_edit(ui, &mut c) { *color = [c[0], c[1], c[2]]; changed = true; }
                    }
                    Some(LayerKind::Shape { shape }) => {
                        crate::kit::section(ui, "forma", p);
                        let current = match shape.kind { ShapeKind::Rect { .. } => "retângulo", ShapeKind::Ellipse { .. } => "elipse", ShapeKind::Polygon { .. } => "polígono", ShapeKind::Star { .. } => "estrela" };
                        egui::ComboBox::from_id_salt("cinema-shape").width(150.0).selected_text(current).show_ui(ui, |ui| {
                            if ui.selectable_label(current == "retângulo", "retângulo").clicked() { shape.kind = ShapeKind::Rect { w: 400.0, h: 200.0, round: 0.0 }; changed = true; }
                            if ui.selectable_label(current == "elipse", "elipse").clicked() { shape.kind = ShapeKind::Ellipse { w: 300.0, h: 300.0 }; changed = true; }
                            if ui.selectable_label(current == "estrela", "estrela").clicked() { shape.kind = ShapeKind::Star { points: 5, outer: 200.0, inner: 90.0 }; changed = true; }
                        });
                        match &mut shape.kind {
                            ShapeKind::Rect { w, h, .. } => {
                                if ui.add(egui::DragValue::new(w).range(1.0..=8000.0).prefix("w ")).changed() { changed = true; }
                                if ui.add(egui::DragValue::new(h).range(1.0..=8000.0).prefix("h ")).changed() { changed = true; }
                            }
                            ShapeKind::Ellipse { w, h } => {
                                if ui.add(egui::DragValue::new(w).range(1.0..=8000.0).prefix("w ")).changed() { changed = true; }
                                if ui.add(egui::DragValue::new(h).range(1.0..=8000.0).prefix("h ")).changed() { changed = true; }
                            }
                            ShapeKind::Star { outer, inner, .. } => {
                                if ui.add(egui::DragValue::new(outer).range(1.0..=4000.0).prefix("raio ")).changed() { changed = true; }
                                if ui.add(egui::DragValue::new(inner).range(0.1..=4000.0).prefix("interno ")).changed() { changed = true; }
                            }
                            _ => {}
                        }
                        if color_edit(ui, &mut shape.fill) { changed = true; }
                    }
                    Some(LayerKind::Image { path }) | Some(LayerKind::Video { path }) | Some(LayerKind::Audio { path }) => {
                        crate::kit::section(ui, "arquivo", p);
                        ui.label(egui::RichText::new(path.as_str()).size(10.5).color(p.faint));
                        if ui.add(egui::TextEdit::singleline(path).desired_width(f32::INFINITY)).changed() { changed = true; }
                    }
                    None => {}
                }
                crate::kit::section(ui, "efeitos", p);
                ui.horizontal_wrapped(|ui| {
                    if crate::kit::quiet(ui, Some(crate::icons::PLUS), "blur", p).clicked() { layer.effects.push(Effect::Blur { radius: 8.0 }); changed = true; }
                    if crate::kit::quiet(ui, Some(crate::icons::PLUS), "glow", p).clicked() { layer.effects.push(Effect::Glow { radius: 20.0, intensity: 0.8, color: [1.0, 1.0, 1.0, 1.0] }); changed = true; }
                    if crate::kit::quiet(ui, Some(crate::icons::PLUS), "sombra", p).clicked() { layer.effects.push(Effect::Shadow { radius: 12.0, dx: 8.0, dy: 10.0, color: [0.0, 0.0, 0.0, 0.7] }); changed = true; }
                    if crate::kit::quiet(ui, Some(crate::icons::SUN), "rim light", p).clicked() { layer.effects.push(Effect::RimLight { settings: techne_core::sprite_light::Settings::default() }); changed = true; }
                    if crate::kit::quiet(ui, Some(crate::icons::FILTER), "retícula", p).clicked() {
                        layer.effects.push(Effect::Halftone { settings: techne_core::halftone::Halftone::default() });
                        changed = true;
                    }
                    if crate::kit::quiet(ui, Some(crate::icons::FILTER), "bordas rasgadas", p).clicked() {
                        // the torn edge should keep the ink and paper of a
                        // halftone already on the layer, so it roughens the print
                        // instead of recolouring it
                        let mut torn = techne_core::halftone::TornEdges::default();
                        if let Some((ink, paper)) = layer.effects.iter().find_map(|e| match e {
                            Effect::Halftone { settings } => Some((settings.ink, settings.paper)),
                            _ => None,
                        }) {
                            torn.ink = ink;
                            torn.paper = paper;
                        }
                        layer.effects.push(Effect::TornEdges { settings: torn });
                        changed = true;
                    }
                });

                let mut del = None;
                for (ei, e) in layer.effects.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(e.label()).size(11.0).color(p.muted));
                        match e {
                            Effect::Blur { radius } => { if ui.add(egui::DragValue::new(radius).range(0.0..=80.0).suffix(" px")).changed() { changed = true; } }
                            Effect::Glow { radius, intensity, .. } => {
                                if ui.add(egui::DragValue::new(radius).range(0.0..=80.0).suffix(" px")).changed() { changed = true; }
                                if ui.add(egui::DragValue::new(intensity).range(0.0..=3.0).speed(0.02)).changed() { changed = true; }
                            }
                            Effect::Shadow { radius, dx, dy, .. } => {
                                if ui.add(egui::DragValue::new(radius).range(0.0..=80.0).suffix(" px")).changed() { changed = true; }
                                if ui.add(egui::DragValue::new(dx).range(-200.0..=200.0).prefix("x ")).changed() { changed = true; }
                                if ui.add(egui::DragValue::new(dy).range(-200.0..=200.0).prefix("y ")).changed() { changed = true; }
                            }
                            Effect::RimLight { settings } => {
                                ui.label(egui::RichText::new(format!("{:.0}° / {:.0}°", settings.angle, settings.elevation)).size(9.5).color(p.faint));
                                if ui.add(egui::DragValue::new(&mut settings.angle).range(0.0..=360.0).suffix("°")).changed() { changed = true; }
                                if ui.add(egui::DragValue::new(&mut settings.elevation).range(-90.0..=90.0).suffix("°")).changed() { changed = true; }
                                if ui.add(egui::DragValue::new(&mut settings.rim_width).range(1.0..=80.0).prefix("w ").suffix(" px")).changed() { changed = true; }
                                if ui.add(egui::DragValue::new(&mut settings.intensity).range(0.0..=3.0).speed(0.02)).changed() { changed = true; }
                                let mut c = settings.rim_color;
                                if color_edit(ui, &mut c) { settings.rim_color = c; changed = true; }
                                if ui.checkbox(&mut settings.flip_green, "normal DirectX").on_hover_text("Verde para baixo, como nos normal maps DirectX").changed() { changed = true; }
                                if ui.checkbox(&mut settings.flip, "inverter lado").changed() { changed = true; }
                                if ui.checkbox(&mut settings.shadow, "sombra").changed() { changed = true; }
                            }
                            Effect::Halftone { settings } => {
                                if ui.add(egui::DragValue::new(&mut settings.size).range(1.0..=80.0).prefix("tam ")).changed() { changed = true; }
                                if ui.add(egui::DragValue::new(&mut settings.contrast).range(0.0..=100.0).prefix("cont ")).changed() { changed = true; }
                            }
                            Effect::TornEdges { .. } => {}
                        }
                        if crate::kit::quiet(ui, Some(crate::icons::X), "tirar", p).clicked() { del = Some(ei); }
                    });
                    // the two print filters carry their ink and paper below the
                    // numbers, so the row above stays readable
                    match e {
                        Effect::Halftone { settings } => {
                            ui.horizontal_wrapped(|ui| {
                                egui::ComboBox::from_id_salt(("cinema-pattern", ei)).width(78.0).selected_text(settings.pattern.label()).show_ui(ui, |ui| {
                                    for pattern in techne_core::halftone::Pattern::ALL {
                                        if ui.selectable_label(settings.pattern == pattern, pattern.label()).clicked() {
                                            settings.pattern = pattern;
                                            changed = true;
                                        }
                                    }
                                });
                                let mut ink = settings.ink;
                                if color_edit(ui, &mut ink) { settings.ink = ink; changed = true; }
                                let mut paper = settings.paper;
                                if color_edit(ui, &mut paper) { settings.paper = paper; changed = true; }
                                ui.label(egui::RichText::new("tinta / papel").size(9.5).color(p.faint));
                            });
                        }
                        Effect::TornEdges { settings } => {
                            ui.horizontal(|ui| {
                                if ui.add(egui::DragValue::new(&mut settings.balance).range(0.0..=100.0).prefix("bal ").speed(0.5)).changed() { changed = true; }
                                if ui.add(egui::DragValue::new(&mut settings.smoothness).range(0.0..=50.0).prefix("suav ").speed(0.3)).changed() { changed = true; }
                                if ui.add(egui::DragValue::new(&mut settings.contrast).range(0.0..=50.0).prefix("cont ").speed(0.3)).changed() { changed = true; }
                            });
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("cores").size(10.0).color(p.faint));
                                let mut ink = settings.ink;
                                if color_edit(ui, &mut ink) { settings.ink = ink; changed = true; }
                                let mut paper = settings.paper;
                                if color_edit(ui, &mut paper) { settings.paper = paper; changed = true; }
                                ui.label(egui::RichText::new("tinta / papel").size(9.5).color(p.faint));
                            });
                        }
                        _ => {}
                    }
                }
                if let Some(i) = del { layer.effects.remove(i); changed = true; }
                if changed {
                    st.cinema.comp.layers[i] = layer;
                }
            });
        });
        } else {
            ui.scope_builder(egui::UiBuilder::new().max_rect(right_body.shrink2(egui::vec2(4.0, 6.0))), |ui| {
                egui::ScrollArea::vertical().id_salt("cinema-tool").auto_shrink([false, false]).show(ui, |ui| {
                    let root = self.vault.as_ref().map(|v| v.root.clone()).unwrap_or_default();
                    changed |= match st.cinema.tab {
                        Tab::Curve => ease_panel(ui, &mut st.cinema, p),
                        Tab::Align => align_panel(ui, &mut st.cinema, &root, p),
                        Tab::Quick => quick_panel(ui, &mut st.cinema, p),
                        Tab::Light => {
                            let apply = st.cinema.light.ui(ui, p, &root, crate::studios::light::Purpose::Motion);
                            if apply {
                                if let Some(i) = st.cinema.selected {
                                    let settings = st.cinema.light.settings.clone();
                                    if let Some(layer) = st.cinema.comp.layers.get_mut(i) {
                                        if let Some(Effect::RimLight { settings: s }) = layer.effects.iter_mut().find(|e| matches!(e, Effect::RimLight { .. })) {
                                            *s = settings;
                                        } else {
                                            layer.effects.push(Effect::RimLight { settings });
                                        }
                                        st.cinema.light.status = "luz aplicada à camada".into();
                                        changed = true;
                                    }
                                } else {
                                    st.cinema.light.status = "escolha uma camada antes de aplicar".into();
                                }
                            }
                            false
                        }
                        Tab::Layer => false,
                    };
                });
            });
        }
        if changed {
            st.cinema.bump();
        }

        // timeline
        let tl = egui::Rect::from_min_max(egui::pos2(full.min.x, body.max.y + 4.0), full.max);
        ui.painter().hline(tl.x_range(), tl.top(), egui::Stroke::new(1.0_f32, p.border));
        let mut key_pick: Option<(u64, Prop, usize, f64)> = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(tl.shrink2(egui::vec2(6.0, 4.0))), |ui| {
            let ruler_h = 18.0;
            let (ruler, rresp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ruler_h), egui::Sense::click_and_drag());
            let total = st.cinema.comp.duration.max(0.1);
            let name_w = 148.0;
            let split = ruler.left() + name_w;
            let tape = egui::Rect::from_min_max(egui::pos2(split, ruler.top()), ruler.max);
            let x_of = |t: f64, r: egui::Rect| r.left() + (t / total).clamp(0.0, 1.0) as f32 * r.width();
            ui.painter().rect_filled(ruler, 0.0, p.bg_secondary);
            ui.painter().vline(split, ruler.y_range(), egui::Stroke::new(0.8_f32, p.border));
            ui.painter().text(egui::pos2(ruler.left() + 6.0, ruler.center().y), egui::Align2::LEFT_CENTER, "CAMADAS", egui::FontId::proportional(8.0), p.faint);
            let step = if total <= 5.0 { 0.5 } else if total <= 30.0 { 1.0 } else { 5.0 };
            let mut t = 0.0;
            while t <= total + 0.001 {
                let x = x_of(t, tape);
                ui.painter().vline(x, ruler.y_range(), egui::Stroke::new(0.6_f32, p.border));
                ui.painter().text(egui::pos2(x + 3.0, ruler.top() + 2.0), egui::Align2::LEFT_TOP, format!("{t:.1}s"), egui::FontId::proportional(9.0), p.faint);
                t += step;
            }
            if let Some(pos) = rresp.interact_pointer_pos() {
                if (rresp.clicked() || rresp.dragged()) && pos.x >= split {
                    let mut t = (((pos.x - split) / tape.width()).clamp(0.0, 1.0) as f64 * total).min(total);
                    if st.cinema.snap_beats {
                        let reach = 10.0 / tape.width().max(1.0) as f64 * total;
                        if let Some(m) = st.cinema.comp.markers.iter().copied().filter(|m| (m - t).abs() <= reach).min_by(|a, b| (a - t).abs().partial_cmp(&(b - t).abs()).unwrap_or(std::cmp::Ordering::Equal)) {
                            t = m;
                        }
                    }
                    st.cinema.time = t;
                    st.cinema.playing = false;
                }
            }
            for m in &st.cinema.comp.markers {
                if *m >= 0.0 && *m <= total {
                    let x = x_of(*m, tape);
                    ui.painter().vline(x, ruler.y_range(), egui::Stroke::new(0.7_f32, p.border_strong));
                    ui.painter().rect_filled(egui::Rect::from_center_size(egui::pos2(x, ruler.bottom() - 2.0), egui::vec2(3.0, 4.0)), 1.0, p.accent_soft);
                }
            }
            let play_x = x_of(st.cinema.time, tape);
            ui.painter().vline(play_x, ruler.y_range(), egui::Stroke::new(1.2_f32, p.accent_strong));
            let top = egui::pos2(play_x, ruler.top() + 1.0);
            ui.painter().add(egui::epaint::PathShape::convex_polygon(vec![top, top + egui::vec2(4.5, 6.0), top + egui::vec2(-4.5, 6.0)], p.accent_strong, egui::Stroke::NONE));
            let rows = egui::Rect::from_min_max(egui::pos2(tl.left() + 6.0, ruler.bottom() + 2.0), egui::pos2(tl.right() - 6.0, tl.bottom() - 4.0));
            ui.painter().rect_filled(rows, 0.0, p.bg);
            let row_h = 22.0;
            let n = st.cinema.comp.layers.len();
            for i in (0..n).rev() {
                let y = rows.top() + (n - 1 - i) as f32 * row_h;
                if y + row_h > rows.bottom() { break; }
                let l = &st.cinema.comp.layers[i];
                let sel = st.cinema.multi.contains(&l.id);
                let rr = egui::Rect::from_min_max(egui::pos2(rows.left(), y), egui::pos2(rows.right(), y + row_h - 2.0));
                if ui.interact(rr, egui::Id::new(("cinema-row", l.id)), egui::Sense::click()).clicked() {
                    st.cinema.selected = Some(i);
                    st.cinema.multi = vec![l.id];
                }
                ui.painter().rect_filled(rr, 2.0, if sel { p.bg_hover } else { p.bg_secondary });
                ui.painter().text(egui::pos2(rr.left() + 7.0, rr.center().y), egui::Align2::LEFT_CENTER, &l.name, egui::FontId::proportional(9.5), if sel { p.text } else { p.muted });
                let bar = egui::Rect::from_min_max(egui::pos2(split + 4.0, rr.top() + 2.0), egui::pos2(rr.right() - 4.0, rr.bottom() - 2.0));
                ui.painter().rect_filled(bar, 2.0, p.bg_secondary);
                let a = x_of(l.start, bar);
                let b = x_of(l.end(st.cinema.comp.duration), bar);
                let clip = egui::Rect::from_min_max(egui::pos2(a, bar.top()), egui::pos2(b.max(a + 2.0), bar.bottom()));
                ui.painter().rect_filled(clip, 2.0, if sel { p.accent_soft } else { p.bg_active });
                if sel {
                    ui.painter().rect_stroke(clip, 2.0, egui::Stroke::new(1.0_f32, p.accent_strong), egui::StrokeKind::Inside);
                }
                for k in st.cinema.keys(i) {
                    let x = x_of(l.start + k, bar);
                    let c = egui::pos2(x, bar.center().y);
                    let here = st.cinema.keysel.is_some_and(|s| s.layer == l.id && s.prop.time(l, s.index).is_some_and(|t| (t - k).abs() < 1e-6));
                    let color = if here { p.accent_strong } else if sel { p.text } else { p.muted };
                    ui.painter().add(egui::epaint::PathShape::convex_polygon(vec![c + egui::vec2(0.0, -3.5), c + egui::vec2(3.5, 0.0), c + egui::vec2(0.0, 3.5), c + egui::vec2(-3.5, 0.0)], color, egui::Stroke::NONE));
                    if here {
                        ui.painter().circle_stroke(c, 5.5, egui::Stroke::new(0.9_f32, p.accent_soft));
                    }
                    let hit = egui::Rect::from_center_size(c, egui::vec2(11.0, 11.0));
                    if ui.interact(hit, egui::Id::new(("cinema-key", l.id, (k * 1000.0).round() as i64)), egui::Sense::click()).clicked() {
                        for prop in Prop::ALL {
                            if let Some(ki) = (0..prop.len_of(l)).find(|ki| prop.time(l, *ki).is_some_and(|t| (t - k).abs() < 1e-6)) {
                                key_pick = Some((l.id, prop, ki, k));
                                break;
                            }
                        }
                    }
                }
            }
            let bars = egui::Rect::from_min_max(egui::pos2(split + 4.0, rows.top()), egui::pos2(rows.right() - 4.0, rows.bottom()));
            for m in &st.cinema.comp.markers {
                if *m >= 0.0 && *m <= total {
                    let x = x_of(*m, bars);
                    ui.painter().vline(x, rows.y_range(), egui::Stroke::new(0.5_f32, p.border));
                }
            }
            let x = x_of(st.cinema.time, bars);
            ui.painter().vline(x, ruler.union(rows).y_range(), egui::Stroke::new(1.2_f32, p.accent_strong));
        });
        if let Some((layer_id, prop, index, local)) = key_pick {
            if let Some(i) = st.cinema.comp.layers.iter().position(|l| l.id == layer_id) {
                st.cinema.selected = Some(i);
                st.cinema.multi = vec![layer_id];
                st.cinema.keysel = Some(KeySel { layer: layer_id, prop, index });
                st.cinema.time = (st.cinema.comp.layers[i].start + local).clamp(0.0, st.cinema.comp.duration);
                st.cinema.tab = Tab::Curve;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comp_com_tres() -> Cinema {
        let mut c = Cinema::default();
        c.comp = Comp::new("teste", 1080, 1920, 30.0, 5.0);
        for i in 0..3 {
            let n = c.comp.add(LayerKind::Shape { shape: ShapeSpec { kind: ShapeKind::Rect { w: 100.0, h: 100.0, round: 0.0 }, ..Default::default() } });
            c.comp.layers[n].transform.position = Animated::new([500.0, 300.0 + i as f32 * 200.0]);
        }
        c.multi = c.comp.layers.iter().map(|l| l.id).collect();
        c.selected = Some(0);
        c
    }

    #[test]
    fn um_preset_escreve_chaves_com_curva() {
        let mut c = Cinema::default();
        c.comp = Comp::new("teste", 1080, 1920, 30.0, 5.0);
        let i = c.comp.add(LayerKind::Solid { color: [1.0, 1.0, 1.0] });
        c.selected = Some(i);
        c.multi = vec![c.comp.layers[i].id];
        c.quick = QuickPreset::Pop;
        c.apply_quick();
        let l = &c.comp.layers[i];
        assert_eq!(l.opacity.keys.len(), 2);
        assert_eq!(l.transform.scale.keys.len(), 2);
        assert!(l.transform.scale.keys[0].ease.is_some(), "a entrada guarda a curva");
        assert!(l.opacity.keys[0].ease.is_some());
    }

    #[test]
    fn alinhar_e_distribuir_movem_as_camadas() {
        let d = tempfile::tempdir().unwrap();
        let mut c = comp_com_tres();
        c.align(AlignEdge::Left, d.path());
        for i in 0..3 {
            let b = c.comp.layer_bounds(&c.comp.layers[i], 0.0, d.path());
            assert!((b.left() - 0.0).abs() < 1e-3, "camada {i}: {b:?}");
        }
        c.distribute_axis(false, false, d.path());
        let a = c.comp.layer_bounds(&c.comp.layers[0], 0.0, d.path());
        let b = c.comp.layer_bounds(&c.comp.layers[1], 0.0, d.path());
        let e = c.comp.layer_bounds(&c.comp.layers[2], 0.0, d.path());
        let g1 = b.top() - a.bottom();
        let g2 = e.top() - b.bottom();
        assert!((g1 - g2).abs() < 1e-3, "vaos diferentes: {g1} / {g2}");
    }

    #[test]
    fn as_batidas_enchem_a_regua() {
        let mut c = Cinema::default();
        c.comp = Comp::new("batida", 1080, 1920, 30.0, 2.0);
        c.bpm = 120.0;
        c.make_beats();
        assert_eq!(c.comp.markers.len(), 5, "{:?}", c.comp.markers);
        assert!((c.comp.markers[0] - 0.0).abs() < 1e-6);
        assert!((c.comp.markers[4] - 2.0).abs() < 1e-6);
        c.beat_offset = 0.25;
        c.make_beats();
        assert!((c.comp.markers[0] - 0.25).abs() < 1e-6);
        assert!(c.comp.markers.len() < 5);
    }

    #[test]
    fn a_resposta_da_chave_chega_ao_desenho() {
        let mut c = Cinema::default();
        c.comp = Comp::new("teste", 64, 64, 30.0, 2.0);
        let i = c.comp.add(LayerKind::Solid { color: [1.0, 0.0, 0.0] });
        let l = &mut c.comp.layers[i];
        l.opacity.set(0.0, 0.0, Interp::Linear);
        l.opacity.set(0.5, 100.0, Interp::Linear);
        l.opacity.keys[1].response = Some(Response { amount: 30.0, frequency: 2.0, decay: 5.0, duration: 1.0, mode: ResponseMode::Oscillate });
        let peak = (50..=120).map(|n| l.opacity.at(n as f64 / 100.0)).fold(f32::MIN, f32::max);
        assert!(peak > 100.5, "a cauda deveria estourar a chave: {peak}");
    }
}
