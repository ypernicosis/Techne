//! Audio studio: the vault's sound, its waveform and trims, recording, and a
//! small step sequencer for beats.
//!
//! Playback is rodio (the same engine as the book soundtrack); decoding for
//! the waveform, the trim, the recording and the beat samples is ffmpeg. A
//! beat is four tracks of sixteen steps, each track a file of the vault.

use crate::app::App;
use crate::studios::{header, Studio};
use techne_core::native::{Kind as NativeKind, Package};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Edit,
    Beat,
    Record,
}

#[derive(Clone, Debug)]
pub struct Media {
    pub path: String,
    pub title: String,
}

/// The sequencer, persisted in `.obsidian/techne/beat.json`.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Beat {
    #[serde(default = "bpm_default")]
    pub bpm: f64,
    #[serde(default = "tracks_default")]
    pub steps: Vec<Vec<bool>>,
    #[serde(default = "samples_default")]
    pub samples: Vec<String>,
    #[serde(skip)]
    pub playing: bool,
    #[serde(skip)]
    pub step: usize,
    #[serde(skip)]
    pub last: Option<Instant>,
}

fn bpm_default() -> f64 {
    92.0
}
fn tracks_default() -> Vec<Vec<bool>> {
    vec![vec![false; 16]; 4]
}
fn samples_default() -> Vec<String> {
    vec![String::new(); 4]
}

impl Default for Beat {
    fn default() -> Self {
        Beat { bpm: bpm_default(), steps: tracks_default(), samples: vec![String::new(); 4], playing: false, step: 0, last: None }
    }
}

impl Beat {
    fn normalize(&mut self) {
        self.bpm = self.bpm.clamp(40.0, 240.0);
        self.steps.resize(4, vec![false; 16]);
        for s in &mut self.steps {
            s.resize(16, false);
        }
        self.samples.resize(4, String::new());
    }
}

struct Record {
    child: std::process::Child,
    path: PathBuf,
    started: Instant,
}

pub struct Audio {
    pub downloads: crate::studios::download::Downloads,
    pub files: Vec<Media>,
    pub filter: String,
    pub selected: Option<String>,
    pub tab: Tab,
    pub duration: f64,
    pub start: f64,
    pub end: f64,
    pub gain: f64,
    peaks: Option<(String, Vec<f32>)>,
    peaks_job: Option<Receiver<Result<(String, Vec<f32>), String>>>,
    pub status: Option<String>,
    pub output_name: String,
    pub output: Option<Receiver<Result<PathBuf, String>>>,
    /// A trim finished; the studio reads the vault again.
    pub trimmed: bool,
    #[cfg(feature = "audio")]
    stream: Option<rodio::OutputStream>,
    #[cfg(feature = "audio")]
    sink: Option<rodio::Sink>,
    pub playing: bool,
    play_from: f64,
    started: Option<Instant>,
    drag: Option<u8>,
    pub device: String,
    record: Option<Record>,
    pub beat: Beat,
}

impl Default for Audio {
    fn default() -> Self {
        Audio {
            downloads: crate::studios::download::Downloads::default(),
            files: Vec::new(),
            filter: String::new(),
            selected: None,
            tab: Tab::default(),
            duration: 0.0,
            start: 0.0,
            end: 0.0,
            gain: 0.0,
            peaks: None,
            peaks_job: None,
            status: None,
            output_name: String::new(),
            output: None,
            trimmed: false,
            #[cfg(feature = "audio")]
            stream: None,
            #[cfg(feature = "audio")]
            sink: None,
            playing: false,
            play_from: 0.0,
            started: None,
            drag: None,
            device: "0".into(),
            record: None,
            beat: Beat::default(),
        }
    }
}

impl Audio {
    pub fn refresh(&mut self, root: &Path) {
        let mut files = Vec::new();
        for e in techne_core::vault::list(root) {
            if !e.folder && techne_core::audio::is_audio(&e.path) {
                let title = e.path.rsplit('/').next().unwrap_or(&e.path).rsplit_once('.').map(|x| x.0.to_string()).unwrap_or_else(|| e.path.clone());
                files.push(Media { path: e.path, title });
            }
        }
        files.sort_by_key(|m| m.path.to_lowercase());
        self.files = files;
        if self.selected.as_ref().is_some_and(|s| !self.files.iter().any(|m| &m.path == s)) {
            self.selected = None;
            self.peaks = None;
            self.stop();
        }
        if let Ok(text) = std::fs::read_to_string(root.join(".obsidian/techne/beat.json")) {
            if let Ok(mut b) = serde_json::from_str::<Beat>(&text) {
                b.normalize();
                b.playing = false;
                b.last = None;
                self.beat = b;
            }
        }
    }

    pub fn save(&mut self, root: &Path) {
        if self.record.is_some() {
            self.record_stop();
        }
        self.save_beat(root);
    }

    pub fn save_beat(&mut self, root: &Path) {
        let path = root.join(".obsidian/techne/beat.json");
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.beat) {
            let _ = std::fs::write(path, text);
        }
    }

    pub(crate) fn select(&mut self, root: &Path, path: &str) {
        self.selected = Some(path.to_string());
        self.peaks = None;
        self.peaks_job = None;
        self.status = None;
        self.stop();
        let abs = root.join(path);
        self.duration = techne_core::audio::duration(&abs).unwrap_or(0.0);
        self.start = 0.0;
        self.end = self.duration;
        self.output_name = format!("{}-corte", path.rsplit('/').next().unwrap_or(path).rsplit_once('.').map(|x| x.0.to_string()).unwrap_or_else(|| "audio".into()));
        let (tx, rx) = mpsc::channel();
        let path2 = path.to_string();
        std::thread::spawn(move || {
            let r = techne_core::audio::peaks(&abs, 900).map(|p| (path2, p));
            let _ = tx.send(r);
        });
        self.peaks_job = Some(rx);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        #[cfg(feature = "audio")]
        if self.playing && self.sink.as_ref().is_some_and(|s| s.empty()) {
            self.playing = false;
            self.started = None;
        }
        if let Some(rx) = &self.peaks_job {
            match rx.try_recv() {
                Ok(Ok((path, peaks))) => {
                    if self.selected.as_deref() == Some(&path) {
                        self.peaks = Some((path, peaks));
                    }
                    self.peaks_job = None;
                }
                Ok(Err(e)) => {
                    self.status = Some(e);
                    self.peaks_job = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.peaks_job = None,
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(200)),
            }
        }
        if let Some(rx) = &self.output {
            match rx.try_recv() {
                Ok(Ok(path)) => {
                    self.status = Some(format!("Corte salvo: {}", path.display()));
                    self.output = None;
                    self.trimmed = true;
                }
                Ok(Err(e)) => {
                    self.status = Some(e);
                    self.output = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.output = None,
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(300)),
            }
        }
        if let Some(r) = &mut self.record {
            if r.child.try_wait().ok().flatten().is_some() {
                let path = self.record.take().map(|r| r.path);
                if let Some(p) = path {
                    self.status = Some(format!("Gravação salva: {}", p.display()));
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
    }

    fn play(&mut self, root: &Path) {
        #[cfg(feature = "audio")]
        {
            let Some(sel) = self.selected.clone() else { return };
            self.stop();
            if self.stream.is_none() {
                match rodio::OutputStreamBuilder::open_default_stream() {
                    Ok(mut s) => {
                        s.log_on_drop(false);
                        self.stream = Some(s);
                    }
                    Err(e) => {
                        self.status = Some(format!("Sem saída de áudio ({e})."));
                        return;
                    }
                }
            }
            let Ok(f) = std::fs::File::open(root.join(&sel)) else {
                self.status = Some("Não consegui abrir o arquivo.".into());
                return;
            };
            let Ok(dec) = rodio::Decoder::try_from(f) else {
                self.status = Some("Formato de áudio não suportado pelo player.".into());
                return;
            };
            use rodio::Source as _;
            let from = self.start.max(0.0);
            let take = (self.end - self.start).max(0.05);
            let src = dec.skip_duration(Duration::from_secs_f64(from)).take_duration(Duration::from_secs_f64(take));
            let sink = rodio::Sink::connect_new(self.stream.as_ref().unwrap().mixer());
            sink.append(src);
            self.sink = Some(sink);
            self.playing = true;
            self.play_from = from;
            self.started = Some(Instant::now());
        }
        #[cfg(not(feature = "audio"))]
        {
            if let Some(sel) = &self.selected {
                let _ = open::that(root.join(sel));
            }
        }
    }

    fn stop(&mut self) {
        #[cfg(feature = "audio")]
        if let Some(s) = self.sink.take() {
            s.stop();
        }
        self.playing = false;
        self.started = None;
    }

    fn position(&self) -> f64 {
        if self.playing {
            self.play_from + self.started.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0)
        } else {
            self.start
        }
    }

    fn trim(&mut self, root: &Path) {
        let Some(sel) = self.selected.clone() else { return };
        let name = if self.output_name.trim().is_empty() { "corte" } else { self.output_name.trim() };
        let rel = format!("Áudio/Editados/{}.wav", techne_core::techne::slug(name));
        let src = root.join(&sel);
        let dst = root.join(&rel);
        let (start, end, gain) = (self.start, self.end, self.gain);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = techne_core::audio::export_trim(&src, &dst, start, end, gain).map(|_| dst);
            let _ = tx.send(r);
        });
        self.output = Some(rx);
        self.status = Some("Cortando…".into());
    }

    fn record_start(&mut self, root: &Path) {
        if self.record.is_some() {
            return;
        }
        let Ok(ff) = techne_core::audio::ffmpeg() else {
            self.status = Some("Instale o ffmpeg para gravar.".into());
            return;
        };
        let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M-%S");
        let rel = format!("Áudio/Gravações/gravação {stamp}.wav");
        let path = root.join(&rel);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut cmd = techne_core::audio::record_cmd(&ff, &self.device, &path);
        cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
        match cmd.spawn() {
            Ok(child) => {
                self.record = Some(Record { child, path: path.clone(), started: Instant::now() });
                self.status = Some("Gravando…".into());
            }
            Err(e) => self.status = Some(format!("Não consegui gravar: {e}")),
        }
    }

    fn record_stop(&mut self) -> Option<PathBuf> {
        let Some(mut r) = self.record.take() else { return None };
        // ffmpeg finishes a WAV on SIGINT; SIGKILL can leave the header open
        #[cfg(unix)]
        {
            let _ = std::process::Command::new("kill").args(["-INT", &r.child.id().to_string()]).status();
            let deadline = Instant::now() + Duration::from_secs(2);
            while r.child.try_wait().ok().flatten().is_none() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            if r.child.try_wait().ok().flatten().is_none() {
                let _ = r.child.kill();
            }
        }
        #[cfg(not(unix))]
        {
            let _ = r.child.kill();
        }
        let _ = r.child.wait();
        self.status = Some(format!("Gravação salva: {}", r.path.display()));
        Some(r.path)
    }

    fn beat_tick(&mut self, root: &Path) {
        if !self.beat.playing {
            return;
        }
        let step_secs = 60.0 / self.beat.bpm.clamp(40.0, 240.0) / 4.0;
        let now = Instant::now();
        let last = *self.beat.last.get_or_insert(now);
        let mut due = ((now - last).as_secs_f64() / step_secs) as usize;
        if due == 0 {
            return;
        }
        due = due.min(16);
        #[cfg(feature = "audio")]
        {
            if self.stream.is_none() {
                if let Ok(mut s) = rodio::OutputStreamBuilder::open_default_stream() {
                    s.log_on_drop(false);
                    self.stream = Some(s);
                }
            }
        }
        for _ in 0..due {
            self.beat.step = (self.beat.step + 1) % 16;
            #[cfg(feature = "audio")]
            let mixer = self.stream.as_ref().map(|s| s.mixer().clone());
            for track in 0..4 {
                if !self.beat.steps[track][self.beat.step] {
                    continue;
                }
                let sample = self.beat.samples[track].clone();
                if sample.is_empty() {
                    continue;
                }
                #[cfg(feature = "audio")]
                if let Some(mixer) = &mixer {
                    if let Ok(f) = std::fs::File::open(root.join(&sample)) {
                        if let Ok(dec) = rodio::Decoder::try_from(f) {
                            mixer.add(dec);
                        }
                    }
                }
            }
        }
        self.beat.last = Some(now);
    }
}

impl App {
    pub(crate) fn audio_ui(&mut self, st: &mut Studio, ui: &mut egui::Ui) -> bool {
        let p = self.palette;
        let act = header(self, st, ui, "audio studio", "trilha, edição, gravação, beats");
        if act.back {
            if let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) {
                st.audio.save_beat(&root);
            }
            st.kind = crate::studios::Kind::Home;
            return true;
        }
        if act.notes {
            if let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) {
                st.audio.save_beat(&root);
            }
            return false;
        }
        let Some(root) = self.vault.as_ref().map(|v| v.root.clone()) else { return true };
        st.audio.poll(ui.ctx());
        if st.audio.trimmed {
            st.audio.trimmed = false;
            if let Some(v) = self.vault.as_mut() {
                v.rescan();
            }
            st.audio.refresh(&root);
        }

        ui.horizontal(|ui| {
            ui.add_space(4.0);
            for (t, label, glyph) in [(Tab::Edit, "editar", crate::icons::SCISSORS), (Tab::Beat, "beat", crate::icons::MUSIC), (Tab::Record, "gravar", crate::icons::MIC)] {
                if crate::kit::chip(ui, Some(glyph), label, st.audio.tab == t, p).clicked() {
                    st.audio.tab = t;
                }
            }
            if crate::kit::quiet(ui, Some(crate::icons::DOWNLOAD), "baixar áudio", p).clicked() {
                st.audio.downloads.open_audio();
            }
            if crate::kit::quiet(ui, Some(crate::icons::SAVE), ".taudio", p).clicked() {
                let content = serde_json::json!({ "selected": st.audio.selected, "start": st.audio.start, "end": st.audio.end, "gain": st.audio.gain, "beat": st.audio.beat });
                let name = st.audio.selected.as_deref().map(|s| s.rsplit('/').next().unwrap_or(s).rsplit_once('.').map(|x| x.0.to_string()).unwrap_or_else(|| s.into())).unwrap_or_else(|| "áudio".into());
                let pkg = Package::new(NativeKind::Audio, &name, content);
                let rel = format!("Áudio/{}.taudio", techne_core::techne::slug(&name));
                match pkg.save(&root.join(&rel)) { Ok(()) => st.audio.status = Some(format!("Salvo em {rel}")), Err(e) => st.audio.status = Some(e) }
            }
            if crate::kit::quiet(ui, Some(crate::icons::FOLDER_OPEN), "abrir .taudio", p).clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("Techne audio", &["taudio"]).pick_file() {
                    match Package::load(&f) {
                        Ok(pkg) => {
                            if let Some(sel) = pkg.content.get("selected").and_then(|s| s.as_str()) {
                                st.audio.select(&root, sel);
                            }
                            st.audio.start = pkg.content.get("start").and_then(|v| v.as_f64()).unwrap_or(0.0);
                            st.audio.end = pkg.content.get("end").and_then(|v| v.as_f64()).unwrap_or(st.audio.duration);
                            st.audio.gain = pkg.content.get("gain").and_then(|v| v.as_f64()).unwrap_or(0.0);
                            if let Some(b) = pkg.content.get("beat") { if let Ok(b) = serde_json::from_value(b.clone()) { st.audio.beat = b; } }
                            st.audio.status = Some(format!("Aberto: {}", f.display()));
                        }
                        Err(e) => st.audio.status = Some(e),
                    }
                }
            }
            if let Some(s) = &st.audio.status {
                ui.add_space(12.0);
                ui.label(egui::RichText::new(s).size(11.5).color(p.muted));
            }
        });
        let downloaded = st.audio.downloads.ui(ui.ctx(), &root, p);
        if !downloaded.is_empty() {
            if let Some(v) = self.vault.as_mut() { v.rescan(); }
            st.audio.refresh(&root);
            if let Some(p) = downloaded.first().and_then(|p| p.strip_prefix(&root).ok()).map(|p| p.to_string_lossy().replace('\\', "/")) {
                st.audio.select(&root, &p);
            }
        }
        crate::kit::hairline(ui, p);

        match st.audio.tab {
            Tab::Edit => {
                // the library on the left, the waveform on the right
                let full = ui.available_rect_before_wrap();
                let left = egui::Rect::from_min_max(full.min, egui::pos2(full.min.x + 220.0, full.max.y));
                let right = egui::Rect::from_min_max(egui::pos2(left.max.x + 10.0, full.min.y), full.max);
                ui.painter().vline(left.max.x + 4.0, full.y_range(), egui::Stroke::new(1.0_f32, p.border));
                let mut pick = None;
                ui.scope_builder(egui::UiBuilder::new().max_rect(left.shrink2(egui::vec2(4.0, 6.0))), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("áudio do cofre").font(crate::kit::medium(12.0)).color(p.text));
                        ui.label(egui::RichText::new(format!("{}", st.audio.files.len())).size(11.0).color(p.faint));
                    });
                    crate::kit::search_field(ui, &mut st.audio.filter, "filtrar", p);
                    egui::ScrollArea::vertical().id_salt("audio-files").auto_shrink([false, false]).show(ui, |ui| {
                        let q = st.audio.filter.to_lowercase();
                        for m in &st.audio.files {
                            if !q.is_empty() && !m.path.to_lowercase().contains(&q) {
                                continue;
                            }
                            let sel = st.audio.selected.as_deref() == Some(m.path.as_str());
                            let r = crate::kit::Row::new(&m.title).icon(crate::icons::MUSIC).selected(sel).show(ui, p);
                            if r.clicked() {
                                pick = Some(m.path.clone());
                            }
                        }
                    });
                });
                if let Some(path) = pick {
                    st.audio.select(&root, &path);
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(right.shrink2(egui::vec2(4.0, 6.0))), |ui| {
                    let Some(sel) = st.audio.selected.clone() else {
                        ui.vertical_centered(|ui| {
                            ui.add_space(ui.available_height() * 0.22);
                            ui.label(crate::kit::icon(crate::icons::VOLUME_2, 34.0).color(p.faint));
                            ui.add_space(12.0);
                            ui.label(egui::RichText::new("Escolha um som à esquerda").font(crate::kit::medium(17.0)).color(p.text));
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new("A forma de onda abre aqui, com o corte, o ganho\ne o que você gravar no microfone.").size(12.5).color(p.muted));
                        });
                        return;
                    };
                    let name = sel.rsplit('/').next().unwrap_or(&sel);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(name).font(crate::kit::medium(15.0)).color(p.text));
                        ui.label(egui::RichText::new(format!("{:.2}s", st.audio.duration)).size(11.5).color(p.faint));
                    });
                    ui.add_space(8.0);
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 150.0), egui::Sense::click_and_drag());
                    ui.painter().rect_filled(rect, 6.0, p.code_bg);
                    let mid = rect.center().y;
                    if let Some((_, peaks)) = &st.audio.peaks {
                        let w = rect.width().max(1.0);
                        let n = peaks.len().max(1);
                        let max = peaks.iter().copied().fold(0.0f32, f32::max).max(0.001);
                        for (i, v) in peaks.iter().enumerate() {
                            let x = rect.left() + w * i as f32 / n as f32;
                            let h = (v / max * rect.height() * 0.46).max(0.5);
                            ui.painter().vline(x, (mid - h)..=(mid + h), egui::Stroke::new(1.0_f32, p.accent_strong));
                        }
                    } else if st.audio.peaks_job.is_some() {
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "lendo a forma de onda…", egui::FontId::proportional(12.0), p.faint);
                    } else {
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "sem forma de onda", egui::FontId::proportional(12.0), p.faint);
                    }
                    // selection
                    if st.audio.duration > 0.0 {
                        let x = |t: f64| rect.left() + (t / st.audio.duration).clamp(0.0, 1.0) as f32 * rect.width();
                        let (a, b) = (x(st.audio.start), x(st.audio.end));
                        ui.painter().rect_filled(egui::Rect::from_x_y_ranges(a..=b, rect.y_range()), 0.0, crate::theme::veil(p.accent_strong, 0.10));
                        for xx in [a, b] {
                            ui.painter().vline(xx, rect.y_range(), egui::Stroke::new(2.0_f32, p.accent_strong));
                        }
                        if st.audio.playing {
                            let px = x(st.audio.position());
                            ui.painter().vline(px, rect.y_range(), egui::Stroke::new(1.5_f32, p.text));
                        }
                        if let Some(pos) = resp.interact_pointer_pos() {
                            let t = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * st.audio.duration;
                            if resp.drag_started() {
                                st.audio.drag = Some(if (pos.x - a).abs() < (pos.x - b).abs() { 0 } else { 1 });
                            }
                            if resp.dragged() {
                                match st.audio.drag {
                                    Some(0) => st.audio.start = t.min(st.audio.end - 0.05).max(0.0),
                                    Some(1) => st.audio.end = t.max(st.audio.start + 0.05).min(st.audio.duration),
                                    _ => {}
                                }
                            }
                            if resp.drag_stopped() {
                                st.audio.drag = None;
                            }
                        }
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if crate::kit::icon_button(ui, if st.audio.playing { crate::icons::PAUSE } else { crate::icons::PLAY }, "tocar a seleção", st.audio.playing, p).clicked() {
                            if st.audio.playing {
                                st.audio.stop();
                            } else {
                                st.audio.play(&root);
                            }
                        }
                        if crate::kit::icon_button(ui, crate::icons::CIRCLE_STOP, "parar", false, p).clicked() {
                            st.audio.stop();
                        }
                        if st.audio.playing {
                            ui.label(egui::RichText::new(format!("{:.2}s", st.audio.position())).monospace().size(11.0).color(p.muted));
                            ui.ctx().request_repaint_after(Duration::from_millis(100));
                        }
                        ui.add_space(16.0);
                        let mut start = st.audio.start;
                        if ui.add(egui::DragValue::new(&mut start).range(0.0..=st.audio.duration.max(0.0)).speed(0.01).prefix("in ").suffix(" s")).changed() {
                            st.audio.start = start.min(st.audio.end - 0.02).max(0.0);
                        }
                        let mut end = st.audio.end;
                        if ui.add(egui::DragValue::new(&mut end).range(st.audio.start.max(0.0)..=st.audio.duration.max(0.1)).speed(0.01).prefix("out ").suffix(" s")).changed() {
                            st.audio.end = end.max(st.audio.start + 0.02);
                        }
                        let mut gain = st.audio.gain;
                        if ui.add(egui::Slider::new(&mut gain, -24.0..=12.0).suffix(" dB").text("ganho")).changed() {
                            st.audio.gain = gain;
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("salvar como").size(12.0).color(p.muted));
                        ui.add(egui::TextEdit::singleline(&mut st.audio.output_name).desired_width(200.0));
                        ui.label(egui::RichText::new(".wav em Áudio/Editados").size(11.0).color(p.faint));
                        if crate::kit::primary(ui, "cortar", p).clicked() && st.audio.output.is_none() {
                            st.audio.trim(&root);
                        }
                    });
                    ui.add_space(2.0);
                    ui.label(egui::RichText::new("O corte leva um fade de 8 ms na entrada e 20 ms na saída. O arquivo original não é tocado.").size(11.0).color(p.faint));
                });
            }
            Tab::Beat => {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("passos de 1/16").font(crate::kit::medium(13.0)).color(p.text));
                    ui.add_space(10.0);
                    let mut bpm = st.audio.beat.bpm;
                    if ui.add(egui::DragValue::new(&mut bpm).range(40.0..=240.0).suffix(" BPM")).changed() {
                        st.audio.beat.bpm = bpm;
                        st.audio.beat.last = Some(Instant::now());
                    }
                    if crate::kit::primary_icon(ui, if st.audio.beat.playing { crate::icons::PAUSE } else { crate::icons::PLAY }, if st.audio.beat.playing { "parar" } else { "tocar beat" }, p).clicked() {
                        st.audio.beat.playing = !st.audio.beat.playing;
                        st.audio.beat.step = 16 - 1;
                        st.audio.beat.last = Some(Instant::now());
                    }
                    if crate::kit::quiet(ui, Some(crate::icons::SAVE), "salvar beat", p).clicked() {
                        st.audio.save_beat(&root);
                        st.audio.status = Some("Beat salvo.".into());
                    }
                });
                ui.add_space(10.0);
                let audios: Vec<String> = st.audio.files.iter().map(|m| m.path.clone()).collect();
                egui::Grid::new("beat-grid").num_columns(18).spacing([4.0, 4.0]).show(ui, |ui| {
                    ui.label("");
                    for s in 0..16 {
                        ui.label(egui::RichText::new(if s % 4 == 0 { format!("{}", s / 4 + 1) } else { "·".into() }).size(10.0).color(p.faint));
                    }
                    for track in 0..4 {
                        let current = if st.audio.beat.samples[track].is_empty() { "escolher sample".to_string() } else { st.audio.beat.samples[track].rsplit('/').next().unwrap_or("").to_string() };
                        egui::ComboBox::from_id_salt(("beat-sample", track)).width(130.0).selected_text(current).show_ui(ui, |ui| {
                            for a in &audios {
                                let n = a.rsplit('/').next().unwrap_or(a);
                                if ui.selectable_label(st.audio.beat.samples[track] == *a, n).clicked() {
                                    st.audio.beat.samples[track] = a.clone();
                                }
                            }
                        });
                        for s in 0..16 {
                            let on = st.audio.beat.steps[track][s];
                            let fill = if on { p.accent_strong } else if s % 4 == 0 { p.bg_active } else { p.bg_secondary };
                            let (rect, r) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
                            ui.painter().rect_filled(rect, 4.0, fill);
                            ui.painter().rect_stroke(rect, 4.0, egui::Stroke::new(1.0_f32, if st.audio.beat.playing && st.audio.beat.step == s { p.text } else { p.border }), egui::StrokeKind::Inside);
                            if r.clicked() {
                                st.audio.beat.steps[track][s] = !on;
                            }
                        }
                        ui.end_row();
                    }
                });
                if st.audio.beat.playing {
                    st.audio.beat_tick(&root);
                    ui.ctx().request_repaint_after(Duration::from_millis(25));
                }
                ui.add_space(10.0);
                ui.label(egui::RichText::new("Cada passo é um sample do cofre. Toque com o botão acima e monte um beat de quatro trilhas;\no arquivo é salvo em .obsidian/techne/beat.json e fica para a próxima sessão.").size(11.5).color(p.faint));
            }
            Tab::Record => {
                ui.add_space(10.0);
                ui.label(egui::RichText::new("Gravar do microfone").font(crate::kit::medium(17.0)).color(p.text));
                ui.add_space(4.0);
                ui.label(egui::RichText::new("A gravação usa o ffmpeg e o dispositivo de entrada do sistema. No macOS, autorize o microfone\nem Ajustes do Sistema › Privacidade e Segurança quando o sistema perguntar.").size(12.0).color(p.muted));
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("dispositivo").size(12.0).color(p.muted));
                    ui.add(egui::TextEdit::singleline(&mut st.audio.device).desired_width(50.0).hint_text("0"));
                    ui.label(egui::RichText::new("índice do AVFoundation (0 é o padrão)").size(11.0).color(p.faint));
                });
                ui.add_space(8.0);
                if st.audio.record.is_some() {
                    let elapsed = st.audio.record.as_ref().map(|r| r.started.elapsed().as_secs_f64()).unwrap_or(0.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("● gravando  {:02}:{:05.2}", (elapsed / 60.0) as i64, elapsed % 60.0)).monospace().size(13.0).color(p.error));
                        if crate::kit::danger(ui, "parar a gravação", p).clicked() {
                            if let Some(path) = st.audio.record_stop() {
                                if let Some(v) = self.vault.as_mut() {
                                    v.rescan();
                                }
                                st.audio.refresh(&root);
                                if let Ok(rel) = path.strip_prefix(&root) {
                                    let rel = rel.to_string_lossy().replace('\\', "/");
                                    st.audio.select(&root, &rel);
                                }
                            }
                        }
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                } else if crate::kit::primary_icon(ui, crate::icons::MIC, "começar a gravar", p).clicked() {
                    st.audio.record_start(&root);
                }
                ui.add_space(14.0);
                crate::kit::section(ui, "gravado recentemente", p);
                let recs: Vec<String> = st.audio.files.iter().filter(|m| m.path.contains("Gravações")).map(|m| m.path.clone()).collect();
                if recs.is_empty() {
                    ui.label(egui::RichText::new("nada gravado ainda").size(12.0).color(p.faint));
                }
                for r in recs {
                    let name = r.rsplit('/').next().unwrap_or(&r);
                    if ui.link(name).clicked() {
                        st.audio.tab = Tab::Edit;
                        st.audio.select(&root, &r);
                    }
                }
            }
        }
        if st.audio.recording() {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        true
    }
}

impl Audio {
    pub fn recording(&self) -> bool {
        self.record.is_some()
    }
}
