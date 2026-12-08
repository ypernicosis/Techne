//! Downloading videos and audio from the web (YouTube, Instagram, X/Twitter,
//! TikTok, and anything else yt-dlp knows). The app never scrapes the sites
//! itself: it drives the installed yt-dlp, which is updated independently.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Video,
    Audio,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub url: String,
    pub mode: Mode,
    /// best, 1080, 720, 480, 360
    pub quality: String,
    pub playlist: bool,
    pub folder: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub url: String,
    pub title: String,
    pub path: String,
    pub site: String,
    pub at: i64,
}

pub fn yt_dlp() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("YT_DLP").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    if let Some(h) = dirs::home_dir() {
        dirs.push(h.join(".local/bin"));
        dirs.push(h.join("Library/Python/3.9/bin"));
        dirs.push(h.join("Library/Python/3.10/bin"));
        dirs.push(h.join("Library/Python/3.11/bin"));
        dirs.push(h.join("Library/Python/3.12/bin"));
        dirs.push(h.join("Library/Python/3.13/bin"));
    }
    dirs.into_iter().map(|d| d.join("yt-dlp")).find(|p| p.is_file())
}

pub fn valid_url(url: &str) -> bool {
    let u = url.trim();
    (u.starts_with("https://") || u.starts_with("http://")) && u.len() > 12 && !u.contains(char::is_whitespace)
}

pub fn site(url: &str) -> &'static str {
    let u = url.to_lowercase();
    if u.contains("youtube.com") || u.contains("youtu.be") { "YouTube" }
    else if u.contains("instagram.com") { "Instagram" }
    else if u.contains("twitter.com") || u.contains("x.com") { "X / Twitter" }
    else if u.contains("tiktok.com") { "TikTok" }
    else if u.contains("vimeo.com") { "Vimeo" }
    else { "web" }
}

fn quality_filter(q: &str) -> Option<String> {
    match q {
        "1080" | "720" | "480" | "360" => Some(format!("[height<={q}]")),
        _ => None,
    }
}

/// The yt-dlp invocation. Public for tests.
pub fn command(program: &Path, req: &Request, dir: &Path) -> std::process::Command {
    let mut c = crate::util::command(program);
    c.arg("--no-warnings").arg("--newline").arg("--trim-filenames").arg("120");
    if !req.playlist {
        c.arg("--no-playlist");
    }
    c.arg("--write-info-json").arg("--write-thumbnail").arg("--convert-thumbnails").arg("jpg");
    if req.mode == Mode::Audio {
        c.args(["-x", "--audio-format", "mp3", "--audio-quality", "0"]);
    } else {
        let f = match quality_filter(&req.quality) {
            Some(q) => format!("bv*{q}+ba/b{q}"),
            None => "bv*+ba/b".to_string(),
        };
        c.args(["-f", &f, "--merge-output-format", "mp4"]);
        c.args(["--recode-video", "mp4"]);
    }
    c.arg("-P").arg(dir);
    c.arg("-o").arg("%(title).160B [%(id)s].%(ext)s");
    c.arg("--print").arg("after_move:filepath");
    c.arg(req.url.trim());
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    c
}

/// Runs yt-dlp and returns (final path, full log). Blocking: worker thread.
pub fn download(req: &Request, root: &Path) -> Result<(PathBuf, String), String> {
    let program = yt_dlp().ok_or_else(|| {
        let hint = if cfg!(windows) { "winget install yt-dlp" } else if cfg!(target_os = "macos") { "brew install yt-dlp" } else { "pipx install yt-dlp" };
        format!("Para baixar vídeos, instale o yt-dlp ({hint}).")
    })?;
    if !valid_url(&req.url) {
        return Err("Cole um link http(s) válido.".into());
    }
    let dir = if req.folder.trim().is_empty() { root.join("Filmes/Baixados") } else { root.join(req.folder.trim()) };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = command(&program, req, &dir).output().map_err(|e| format!("Não consegui rodar o yt-dlp: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let log = format!("{stdout}{stderr}");
    if !out.status.success() {
        return Err(log.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("o yt-dlp falhou").trim().to_string());
    }
    // `--print after_move:filepath` puts the final file path on its own line
    let path = stdout.lines().rev().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('[')).map(PathBuf::from).ok_or("o yt-dlp não informou o arquivo final")?;
    let path = if path.is_absolute() { path } else { dir.join(path) };
    Ok((path, log))
}

pub fn history_path(root: &Path) -> PathBuf {
    root.join(".obsidian/techne/downloads.json")
}

pub fn load_history(root: &Path) -> Vec<Record> {
    std::fs::read_to_string(history_path(root)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn add_history(root: &Path, rec: Record) -> Result<(), String> {
    let mut h = load_history(root);
    h.retain(|r| r.path != rec.path);
    h.insert(0, rec);
    h.truncate(100);
    let p = history_path(root);
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())?; }
    std::fs::write(p, serde_json::to_string_pretty(&h).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconhece_os_servicos() {
        assert_eq!(site("https://www.youtube.com/watch?v=x"), "YouTube");
        assert_eq!(site("https://youtu.be/x"), "YouTube");
        assert_eq!(site("https://www.instagram.com/reel/x/"), "Instagram");
        assert_eq!(site("https://x.com/a/status/1"), "X / Twitter");
        assert_eq!(site("https://www.tiktok.com/@a/video/1"), "TikTok");
    }

    #[test]
    fn valida_link() {
        assert!(valid_url("https://www.youtube.com/watch?v=abc"));
        assert!(!valid_url("www.youtube.com"));
        assert!(!valid_url("file:///tmp/a.mp4"));
    }

    #[test]
    fn o_comando_pede_mp4_e_a_pasta() {
        let d = tempfile::tempdir().unwrap();
        let req = Request { url: "https://youtu.be/x".into(), mode: Mode::Video, quality: "720".into(), playlist: false, folder: String::new() };
        let args: Vec<String> = command(Path::new("/yt-dlp"), &req, d.path()).get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        let all = args.join(" ");
        assert!(all.contains("--no-playlist"), "{all}");
        assert!(all.contains("height<=720"), "{all}");
        assert!(all.contains("--merge-output-format mp4"), "{all}");
        assert!(all.contains(d.path().to_string_lossy().as_ref()), "{all}");
    }

    #[test]
    fn o_modo_audio_extrai_mp3() {
        let d = tempfile::tempdir().unwrap();
        let req = Request { url: "https://youtu.be/x".into(), mode: Mode::Audio, quality: "best".into(), playlist: true, folder: String::new() };
        let args: Vec<String> = command(Path::new("/yt-dlp"), &req, d.path()).get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        let all = args.join(" ");
        assert!(all.contains("-x --audio-format mp3"), "{all}");
        assert!(!all.contains("--no-playlist"), "{all}");
    }
}
