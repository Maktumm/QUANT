use crate::extras;
use crate::pictures;
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

pub type Result<T> = std::result::Result<T, String>;
pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Deserialize, Debug)]
pub struct Job {
    pub kind: String,
    pub source: String,
    pub option: String,
}

fn youtube(text: &str) -> Result<String> {
    let s = text.trim();
    let raw = if s.starts_with("https://") || s.starts_with("http://") {
        s.to_owned()
    } else {
        format!("https://{s}")
    };
    let msg = "Vlož odkaz na jedno video z YouTube.";
    let url = url::Url::parse(&raw).map_err(|_| msg)?;
    let mut path = url.path_segments().ok_or(msg)?;
    let id = match url.host_str().unwrap_or_default() {
        "youtu.be" => path.next().map(String::from),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com" => {
            match path.next() {
                Some("watch") => url
                    .query_pairs()
                    .find(|(k, _)| k == "v")
                    .map(|(_, v)| v.into_owned()),
                Some("shorts" | "live" | "embed") => path.next().map(String::from),
                _ => None,
            }
        }
        _ => None,
    }
    .ok_or(msg)?;
    if id.len() != 11
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        return Err(msg.into());
    }
    Ok(format!("https://www.youtube.com/watch?v={id}"))
}

pub fn tools() -> PathBuf {
    let dir = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("tools");
    // Cargo places tests and local builds below target/. A distributed
    // release always uses its own tools directory, regardless of the CWD.
    if !dir.is_dir() {
        if let Some(root) = dir
            .ancestors()
            .find(|p| p.file_name().is_some_and(|s| s == "target"))
            .and_then(Path::parent)
            && root.join("Cargo.toml").is_file()
            && root.join("tools").is_dir()
        {
            return root.join("tools");
        }
        // Packages and AppImages are read-only, so optional tools and models
        // can also live in the user's data folder.
        #[cfg(not(windows))]
        if let Some(user) = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        {
            return user.join("QUANT/tools");
        }
    }
    dir
}
/// Platform file name for a bundled tool. The interface and the job engine
/// always refer to the Windows names; Linux drops `.exe` and maps the ONNX
/// Runtime DLL to its shared library name.
pub fn tool_file_name(name: &str) -> String {
    #[cfg(windows)]
    {
        name.to_owned()
    }
    #[cfg(not(windows))]
    {
        if name == "onnxruntime.dll" {
            "libonnxruntime.so".into()
        } else {
            name.strip_suffix(".exe").unwrap_or(name).to_owned()
        }
    }
}
/// Bundled copy next to the executable first, otherwise whatever the system PATH provides.
pub fn tool(name: &str) -> PathBuf {
    let name = tool_file_name(name);
    let bundled = tools().join(&name);
    if bundled.is_file() {
        bundled
    } else {
        PathBuf::from(name)
    }
}
pub fn hidden(mut cmd: Command) -> Command {
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.stdin(Stdio::null());
    cmd
}
/// RGBA8 pixels in display orientation followed by little-endian width and height.
/// Keep unassociated alpha so transparent pixels retain the source RGB values.
pub fn finder_pixels(path: &Path) -> Result<Vec<u8>> {
    if !path.is_absolute() || !path.is_file() {
        return Err("Vyber existující místní soubor.".into());
    }
    let img = pictures::read(path)?.into_rgba8();
    let (w, h) = img.dimensions();
    let mut pixels = img.into_raw();
    pixels.extend(w.to_le_bytes());
    pixels.extend(h.to_le_bytes());
    Ok(pixels)
}

const ONLINE: &[&str] = &[
    "ytvideo",
    "ytaudio",
    "tiktokvideo",
    "tiktokaudio",
    "twitchvideo",
    "twitchaudio",
    "kickvideo",
    "kickaudio",
    "instagramvideo",
    "instagramaudio",
    "streamablevideo",
    "streamableaudio",
    "dailymotionvideo",
    "dailymotionaudio",
    "twittervideo",
    "twitteraudio",
];
const RESIZABLE: &[&str] = &[
    "ytvideo",
    "twitchvideo",
    "kickvideo",
    "streamablevideo",
    "dailymotionvideo",
    "twittervideo",
];

pub fn dependencies() -> std::collections::BTreeMap<&'static str, Vec<&'static str>> {
    let dir = tools();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let on_path = |name: &str| {
        let name = tool_file_name(name);
        tool(&name).is_absolute()
            || std::env::split_paths(&path).any(|p| p.is_absolute() && p.join(&name).is_file())
    };
    let mut missing = std::collections::BTreeMap::new();
    let mut media = Vec::new();
    if !on_path("ffmpeg.exe") {
        media.push("FFmpeg");
    }
    for id in ["mega", "gif", "mute", "frame", "volume"] {
        missing.insert(id, media.clone());
    }
    for &id in extras::AUDIO.iter().chain(extras::VIDEO) {
        missing.insert(id, media.clone());
    }
    for &id in extras::IMAGE {
        missing.insert(id, Vec::new());
    }
    for id in [
        "count",
        "case",
        "lines",
        "json",
        "b64",
        "urlencode",
        "password",
        "uuid",
        "color",
        "epoch",
        "units",
        "percent",
        "watch",
        "countdown",
        "draw",
    ] {
        missing.insert(id, Vec::new());
    }
    missing.insert("extract", media.clone());
    missing.insert("compress", media.clone());
    missing.insert("clipping", media.clone());
    missing.insert("capture", media.clone());
    if !on_path("ffprobe.exe") {
        media.push("ffprobe");
    }
    for id in ["fit", "reframe", "voicesplit"] {
        missing.insert(id, media.clone());
    }
    if !on_path("node.exe") {
        media.push("Node.js");
    }
    let node_bundled = || {
        dir.join(tool_file_name("node.exe")).is_file()
            || (!cfg!(windows) && on_path("node.exe"))
    };
    let ytdlp_available = || {
        dir.join(tool_file_name("yt-dlp.exe")).is_file()
            || (!cfg!(windows) && on_path("yt-dlp.exe"))
    };
    if !ytdlp_available() {
        media.push("yt-dlp.exe");
    }
    for &id in ONLINE {
        missing.insert(id, media.clone());
    }
    let mut cutout = Vec::new();
    if !dir.join("u2netp.onnx").is_file() {
        cutout.push("u2netp.onnx");
    }
    let runtime_missing = if cfg!(windows) {
        !on_path("onnxruntime.dll")
            && !std::env::var_os("SystemRoot")
                .is_some_and(|p| PathBuf::from(p).join("System32/onnxruntime.dll").is_file())
    } else {
        !on_path("onnxruntime.dll")
    };
    if runtime_missing {
        cutout.push("ONNX Runtime");
    }
    missing.insert("cutout", cutout);
    for id in [
        "palette",
        "imageinfo",
        "contrast",
        "shades",
        "gradient",
        "finder",
        "convert",
        "qr",
        "resize",
        "clicker",
        "display",
        "mixer",
        "microphone",
        "phone",
        "voice",
        "narration",
        "screenshot",
        "ocr",
        "sorter",
        "island",
        "pocket",
        "pulse",
        "disk",
        "uninstall",
        "rotate",
    ] {
        missing.insert(id, Vec::new());
    }
    #[cfg(windows)]
    missing.insert("restore", Vec::new());
    #[cfg(not(windows))]
    missing.insert(
        "restore",
        if on_path("photorec") {
            Vec::new()
        } else {
            vec!["PhotoRec (testdisk)"]
        },
    );
    for item in [
        "translate",
        "filelink",
        "wifimic",
        "wificam",
        "deck",
        "portal",
        "touchpad",
        "clipboard",
        "second",
        "speaker",
    ] {
        missing.insert(
            item,
            if node_bundled() {
                vec![]
            } else {
                vec!["Node.js"]
            },
        );
    }
    #[cfg(not(windows))]
    {
        let tesseract = if on_path("tesseract") {
            Vec::new()
        } else {
            vec!["Tesseract OCR"]
        };
        let mut needed = if node_bundled() {
            Vec::new()
        } else {
            vec!["Node.js"]
        };
        needed.extend(tesseract.iter().copied());
        missing.insert("translate", needed);
        missing.insert("ocr", tesseract);
    }
    missing
}
pub fn media_url(job: &Job) -> Result<String> {
    if job.kind.starts_with("yt") {
        return youtube(&job.source);
    }
    let s = job.source.trim();
    let raw = if s.contains("://") {
        s.to_owned()
    } else {
        format!("https://{s}")
    };
    let msg = "Vlož veřejný odkaz na jeden klip nebo záznam z vybrané služby.";
    let url = url::Url::parse(&raw).map_err(|_| msg)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err(msg.into());
    }
    let path = url.path().trim_matches('/');
    let parts = path.split('/').collect::<Vec<_>>();
    let safe = |s: &str| {
        !s.is_empty()
            && s.len() < 200
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
    };
    if matches!(job.kind.as_str(), "instagramvideo" | "instagramaudio") {
        if !matches!(
            url.host_str(),
            Some("instagram.com" | "www.instagram.com" | "m.instagram.com")
        ) {
            return Err(msg.into());
        }
        let (kind, code) = match parts.as_slice() {
            [kind, code] => (*kind, *code),
            [user, kind, code] if !user.is_empty() => (*kind, *code),
            _ => return Err(msg.into()),
        };
        let kind = match kind {
            "reel" | "reels" => "reel",
            "p" | "tv" => kind,
            _ => return Err(msg.into()),
        };
        if !safe(code) {
            return Err(msg.into());
        }
        return Ok(format!("https://www.instagram.com/{kind}/{code}/"));
    }
    if matches!(job.kind.as_str(), "tiktokvideo" | "tiktokaudio") {
        let host = url.host_str().unwrap_or_default();
        let short = |code: &str| {
            (4..=64).contains(&code.len())
                && code
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        };
        let numeric =
            |s: &str| (10..=24).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit());
        return match (host, parts.as_slice()) {
            ("vm.tiktok.com" | "vt.tiktok.com", [code]) if short(code) => {
                Ok(format!("https://{host}/{code}/"))
            }
            ("tiktok.com" | "www.tiktok.com", ["t", code]) if short(code) => {
                Ok(format!("https://www.tiktok.com/t/{code}/"))
            }
            ("tiktok.com" | "www.tiktok.com" | "m.tiktok.com", [user, "video", id])
                if user.starts_with('@')
                    && (2..=65).contains(&user.len())
                    && user[1..]
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                    && numeric(id) =>
            {
                Ok(format!("https://www.tiktok.com/{user}/video/{id}"))
            }
            _ => Err("Vlož odkaz na jedno video z TikToku.".into()),
        };
    }
    if !parts.iter().all(|s| safe(s)) {
        return Err(msg.into());
    }
    let host = url.host_str().unwrap_or_default();
    let numeric = |id: &str| id.len() <= 20 && id.bytes().all(|c| c.is_ascii_digit());
    if matches!(job.kind.as_str(), "streamablevideo" | "streamableaudio") {
        return match (host, parts.as_slice()) {
            ("streamable.com" | "www.streamable.com", [id] | ["e", id])
                if (2..=32).contains(&id.len())
                    && id.bytes().all(|c| c.is_ascii_alphanumeric()) =>
            {
                Ok(format!("https://streamable.com/{id}"))
            }
            _ => Err(msg.into()),
        };
    }
    if matches!(job.kind.as_str(), "dailymotionvideo" | "dailymotionaudio") {
        let code = match (host, parts.as_slice()) {
            ("www.dailymotion.com" | "dailymotion.com", ["video", code]) | ("dai.ly", [code]) => {
                code.split('_').next().unwrap_or_default()
            }
            _ => return Err(msg.into()),
        };
        if code.len() < 3 || !code.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err(msg.into());
        }
        return Ok(format!("https://www.dailymotion.com/video/{code}"));
    }
    if matches!(job.kind.as_str(), "twittervideo" | "twitteraudio") {
        if matches!(
            host,
            "x.com" | "www.x.com" | "twitter.com" | "www.twitter.com" | "mobile.twitter.com"
        ) && let [user, "status", id] = parts.as_slice()
            && user.len() <= 15
            && !user.contains('-')
            && numeric(id)
        {
            return Ok(format!("https://twitter.com/{user}/status/{id}"));
        }
        return Err(msg.into());
    }
    if job.kind.starts_with("twitch") {
        match (host, parts.as_slice()) {
            ("clips.twitch.tv", [id]) => return Ok(format!("https://clips.twitch.tv/{id}")),
            ("twitch.tv" | "www.twitch.tv" | "m.twitch.tv", [channel, "clip", id]) => {
                return Ok(format!("https://www.twitch.tv/{channel}/clip/{id}"));
            }
            ("twitch.tv" | "www.twitch.tv" | "m.twitch.tv", ["videos", id])
                if id.bytes().all(|c| c.is_ascii_digit()) =>
            {
                return Ok(format!("https://www.twitch.tv/videos/{id}"));
            }
            _ => {}
        }
    } else if matches!(job.kind.as_str(), "kickvideo" | "kickaudio")
        && matches!(host, "kick.com" | "www.kick.com")
    {
        match parts.as_slice() {
            [name, "videos", id]
                if id.len() == 36 && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') =>
            {
                return Ok(format!("https://kick.com/{name}/videos/{id}"));
            }
            [name, "clips", id] if id.starts_with("clip_") => {
                return Ok(format!("https://kick.com/{name}/clips/{id}"));
            }
            [name] => {
                if let Some((_, id)) = url
                    .query_pairs()
                    .find(|(k, v)| k == "clip" && v.starts_with("clip_") && safe(v))
                {
                    return Ok(format!("https://kick.com/{name}/clips/{id}"));
                }
            }
            _ => {}
        }
    }
    Err(msg.into())
}
#[cfg(test)]
mod link_tests {
    use super::*;
    #[test]
    fn additional_downloaders() {
        for (site, source, expected) in [
            (
                "streamable",
                "streamable.com/e/dnd1?ref=test",
                "https://streamable.com/dnd1",
            ),
            (
                "streamable",
                "streamable.com/123",
                "https://streamable.com/123",
            ),
            (
                "dailymotion",
                "dai.ly/x5e9eog",
                "https://www.dailymotion.com/video/x5e9eog",
            ),
            (
                "dailymotion",
                "dailymotion.com/video/x123_test",
                "https://www.dailymotion.com/video/x123",
            ),
            (
                "twitter",
                "x.com/Example/status/123456?s=20",
                "https://twitter.com/Example/status/123456",
            ),
            (
                "twitter",
                "twitter.com/i/status/123",
                "https://twitter.com/i/status/123",
            ),
        ] {
            for (mode, quality, format) in [("audio", "192", "mp3"), ("video", "720", "mp4")] {
                let mut job = Job {
                    kind: format!("{site}{mode}"),
                    option: quality.into(),
                    source: source.into(),
                };
                assert_eq!(media_url(&job).unwrap(), expected);
                let cmd = yt(&job, Path::new(".")).unwrap();
                assert!(cmd.get_args().any(|arg| arg == format));
                assert_eq!(cmd.get_args().last().unwrap(), expected);
                for bad in [
                    "streamable.com/user/test",
                    "streamable.com.evil.example/123",
                    "x.com/test",
                    "x.com/test/status/test",
                    "dai.ly/a%2Fb",
                    "dailymotion.com/playlist/x123",
                    "https://x.com@evil.example/user/status/123",
                    "kick.com/name/clips/clip_123",
                ] {
                    job.source = bad.into();
                    assert!(media_url(&job).is_err(), "{site} accepted {bad}");
                }
            }
        }
    }
    #[test]
    fn instagram_links_and_formats() {
        for kind in ["instagramvideo", "instagramaudio"] {
            let mut job = Job {
                kind: kind.into(),
                source: "instagram.com/demo/reels/A_B-12/?igsh=abc".into(),
                option: "192".into(),
            };
            assert_eq!(media_url(&job).unwrap(), "https://www.instagram.com/reel/A_B-12/");
            job.source = "https://www.instagram.com/p/ABC123/".into();
            let cmd = yt(&job, Path::new(".")).unwrap();
            let format = if kind == "instagramvideo" { "mp4" } else { "mp3" };
            assert!(cmd.get_args().any(|arg| arg == format));
            for bad in ["instagram.com/demo/", "instagram.com.example.org/p/abc", "instagram.com/p/a%2Fb"] {
                job.source = bad.into();
                assert!(media_url(&job).is_err());
            }
        }
    }
    #[test]
    fn shorts_and_tiktok() {
        for kind in ["ytvideo", "ytaudio"] {
            let job = Job {
                kind: kind.into(),
                source: "https://www.youtube.com/shorts/abcdefghijk?si=test".into(),
                option: "1080".into(),
            };
            assert_eq!(
                media_url(&job).unwrap(),
                "https://www.youtube.com/watch?v=abcdefghijk"
            );
        }
        for kind in ["tiktokvideo", "tiktokaudio"] {
            for source in [
                "https://www.tiktok.com/@demo.name/video/7212345678901234567?share=test",
                "vm.tiktok.com/ZM123456/",
                "https://vt.tiktok.com/ZM123456/",
                "www.tiktok.com/t/ZM123456/",
            ] {
                let job = Job {
                    kind: kind.into(),
                    source: source.into(),
                    option: "192".into(),
                };
                let url = media_url(&job).unwrap();
                assert!(!url.contains('?'));
                let cmd = yt(&job, Path::new(".")).unwrap();
                assert_eq!(cmd.get_args().last().unwrap(), std::ffi::OsStr::new(&url));
            }
        }
    }
    #[test]
    fn platforms() {
        for (kind, url, ok) in [
            ("tiktokvideo", "https://www.tiktok.com/@demo", false),
            (
                "tiktokaudio",
                "https://vm.tiktok.com.example.com/abcdef",
                false,
            ),
            ("tiktokvideo", "https://www.tiktok.com/@demo/live", false),
            ("twitchvideo", "https://www.twitch.tv/videos/123?t=12", true),
            ("twitchaudio", "clips.twitch.tv/GoodClip", true),
            ("twitchvideo", "www.twitch.tv/name/clip/ABC-def", true),
            (
                "kickvideo",
                "https://kick.com/name/videos/af637784-47c6-40c3-9bc5-be2fc0776bba",
                true,
            ),
            (
                "kickaudio",
                "kick.com/name?clip=clip_01HNVPCGM8YK6Y0B4ARPF5VHS3",
                true,
            ),
            ("twitchaudio", "https://kick.com/name/clips/clip_123", false),
            (
                "kickvideo",
                "https://kick.com.evil.example/name/clips/clip_123",
                false,
            ),
            ("twitchaudio", "file:///tmp/test", false),
            ("kickvideo", "https://kick.com/name", false),
        ] {
            let job = Job {
                kind: kind.into(),
                source: url.into(),
                option: "192".into(),
            };
            assert_eq!(media_url(&job).is_ok(), ok, "{url}");
        }
    }
}
mod download;
#[cfg(test)]
fn yt(job: &Job, dir: &Path) -> Result<Command> {
    yt_command(job, dir, download::Mode::Preferred)
}

fn yt_command(job: &Job, dir: &Path, mode: download::Mode) -> Result<Command> {
    #[cfg(windows)]
    let mut cmd = Command::new(tools().join("yt-dlp.exe"));
    #[cfg(not(windows))]
    let mut cmd = Command::new(tool("yt-dlp.exe"));
    cmd.current_dir(dir).args([
        "--ignore-config",
        "--no-playlist",
        "--no-remote-components",
        "--newline",
        "--progress-delta",
        "0.5",
        "--progress-template",
        "download:QUANT:%(progress._percent_str)s",
        "--no-colors",
        "--socket-timeout",
        "20",
        "--retries",
        "2",
        "--fragment-retries", "2",
        "--extractor-retries", "1",
        "--abort-on-unavailable-fragments",
        "--match-filter",
        "!is_live",
        "-o",
        "%(title).85s [%(id)s].%(ext)s",
    ]);
    #[cfg(windows)]
    cmd.arg("--windows-filenames");
    let ffmpeg = tool("ffmpeg.exe");
    if ffmpeg.is_absolute() {
        cmd.arg("--ffmpeg-location").arg(ffmpeg);
    }
    let node = tool("node.exe");
    cmd.arg("--js-runtimes").arg(if node.is_absolute() {
        format!("node:{}", node.display())
    } else {
        "node".into()
    });
    download::configure(&mut cmd, job, mode)?;
    if job.kind.starts_with("instagram") || job.kind.starts_with("twitter") {
        cmd.args(["--playlist-items", "1"]);
    }
    cmd.arg("--").arg(media_url(job)?);
    Ok(cmd)
}

fn ffmpeg(job: &Job, path: &Path) -> Result<Command> {
    let mut cmd = Command::new(tool("ffmpeg.exe"));
    cmd.args([
        "-hide_banner",
        "-nostdin",
        "-v",
        "error",
        "-n",
        "-protocol_whitelist",
        "file,pipe",
    ]);
    if job.kind == "frame" {
        let at = job
            .option
            .parse::<f64>()
            .map_err(|_| "Neplatný čas snímku.")?;
        if !(0.0..=86400.0).contains(&at) {
            return Err("Neplatný čas snímku.".into());
        }
        cmd.args(["-ss", &format!("{at:.3}")]);
    }
    if job.kind == "repeat" {
        cmd.args(["-stream_loop", &extras::loops(&job.option)?]);
    }
    cmd.arg("-i").arg(&job.source);
    match job.kind.as_str() {
        k if extras::VIDEO.contains(&k) || extras::AUDIO.contains(&k) => {
            extras::filters(job, &mut cmd)?
        }
        "frame" => {
            cmd.args(["-map", "0:V:0", "-frames:v", "1", "-an", "-update", "1"]);
        }
        "volume" => {
            let value = job
                .option
                .parse::<u16>()
                .ok()
                .filter(|v| (1..=400).contains(v))
                .ok_or("Neplatná hlasitost.")?;
            cmd.args([
                "-map",
                "0:a:0",
                "-vn",
                "-af",
                &format!(
                    "volume={:.2},alimiter=limit=0.97:level=false{}",
                    value as f32 / 100.,
                    extras::LATENCY
                ),
                "-c:a",
                "libmp3lame",
                "-q:a",
                "2",
            ]);
        }
        "gif" if ["3", "5", "10"].contains(&job.option.as_str()) => {
            cmd.args(["-t",&job.option,"-map","0:V:0","-an","-vf","fps=12,scale=min(640\\,iw):-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse","-loop","0"]);
        }
        "mute" => {
            cmd.args([
                "-map",
                "0:V:0",
                "-an",
                "-vf",
                "pad=ceil(iw/2)*2:ceil(ih/2)*2",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "18",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart",
            ]);
        }
        "compress" if ["23", "28", "33"].contains(&job.option.as_str()) => {
            cmd.args([
                "-map",
                "0:V:0",
                "-map",
                "0:a:0?",
                "-vf",
                "scale=trunc(iw/2)*2:trunc(ih/2)*2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-preset",
                "veryfast",
                "-crf",
                &job.option,
                "-threads",
                "6",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
                "-movflags",
                "+faststart",
            ]);
        }
        "extract" => {
            cmd.args(["-map", "0:a:0", "-vn"]);
            match job.option.as_str() {
                "mp3" => cmd.args(["-c:a", "libmp3lame", "-q:a", "2"]),
                "wav" => cmd.args(["-c:a", "pcm_s16le"]),
                "flac" => cmd.args(["-c:a", "flac"]),
                _ => return Err("Neplatný formát.".into()),
            };
        }
        _ => return Err("Neplatná volba.".into()),
    }
    cmd.arg(path);
    Ok(cmd)
}

pub(crate) fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::SeqCst) {
        Err("Zrušeno".into())
    } else {
        Ok(())
    }
}

static DOWNLOAD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub fn download_percent() -> Option<usize> {
    DOWNLOAD.load(Ordering::Relaxed).checked_sub(1)
}
fn percent_line(line: &str) -> Option<usize> {
    let n: f32 = line
        .trim()
        .strip_prefix("QUANT:")?
        .trim()
        .strip_suffix('%')?
        .parse()
        .ok()?;
    (0.0..=100.0).contains(&n).then(|| n.round() as usize)
}
#[test]
fn download_lines() {
    assert_eq!(percent_line("QUANT:  24.7%"), Some(25));
    assert_eq!(percent_line("QUANT:  N/A"), None);
    assert_eq!(percent_line("other 23%"), None);
}
pub(crate) fn run(cmd: Command, dir: &Path, cancel: &AtomicBool) -> Result<()> {
    check(cancel)?;
    let log = dir.join("stderr.log");
    let report = Path::new(cmd.get_program())
        .file_name()
        .is_some_and(|s| s == tool_file_name("yt-dlp.exe").as_str());
    let mut cmd = hidden(cmd);
    let mut child = cmd
        .stdout(if report {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(fs::File::create(&log).map_err(err)?)
        .spawn()
        .map_err(|e| format!("Nelze spustit {}. {e}", cmd.get_program().to_string_lossy()))?;
    if let Some(pipe) = child.stdout.take() {
        thread::spawn(move || {
            use std::io::BufRead;
            for line in std::io::BufReader::new(pipe)
                .split(b'\n')
                .map_while(|r| r.ok())
            {
                if let Some(n) = percent_line(&String::from_utf8_lossy(&line)) {
                    DOWNLOAD.store(n + 1, Ordering::Relaxed);
                }
            }
            DOWNLOAD.store(0, Ordering::Relaxed);
        });
    }
    loop {
        if let Some(status) = child.try_wait().map_err(err)? {
            if status.success() {
                return Ok(());
            }
            let mut data = Vec::new();
            if let Ok(file) = fs::File::open(&log) {
                let _ = file.take(64000).read_to_end(&mut data);
            }
            let details = String::from_utf8_lossy(&data);
            if details.contains("video is unavailable") {
                return Err("Video není dostupné. Zkus jiné veřejné video.".into());
            }
            if details.contains("Sign in") {
                return Err("Služba vyžaduje přihlášení. Zkus jiné veřejné video.".into());
            }
            if details.contains("matches no streams") {
                return Err("Soubor neobsahuje požadovanou stopu.".into());
            }
            let line = details
                .lines()
                .find(|x| x.starts_with("ERROR"))
                .or_else(|| details.lines().next())
                .unwrap_or("Převod se nepovedl.");
            return Err(line.chars().take(350).collect());
        }
        if cancel.load(Ordering::SeqCst) {
            #[cfg(windows)]
            {
                let _ = Command::new("taskkill.exe")
                    .creation_flags(0x08000000)
                    .args(["/PID", &child.id().to_string(), "/T", "/F"])
                    .output();
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err("Zrušeno".into());
        }
        thread::sleep(Duration::from_millis(150));
    }
}

// Create the final name only after the conversion succeeds. Never replace an existing file.
pub fn publish(path: &Path, output: &Path) -> Result<PathBuf> {
    let stem = path.file_stem().unwrap().to_string_lossy();
    let ext = path.extension().unwrap().to_string_lossy();
    for i in 1..=9999 {
        let name = if i == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({i}).{ext}")
        };
        let dest = output.join(name);
        match fs::hard_link(path, &dest) {
            Ok(()) => return Ok(dest),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => {
                let mut from = fs::File::open(path).map_err(err)?;
                let mut to = match fs::File::create_new(&dest) {
                    Ok(f) => f,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(err(e)),
                };
                if let Err(e) = std::io::copy(&mut from, &mut to) {
                    drop(to);
                    let _ = fs::remove_file(dest);
                    return Err(err(e));
                }
                return Ok(dest);
            }
        }
    }
    Err("Příliš mnoho souborů se stejným názvem.".into())
}

// Some clip services advertise only the source format or omit its dimensions.
fn cap_video(file: PathBuf, max: &str, dir: &Path, cancel: &AtomicBool) -> Result<PathBuf> {
    check(cancel)?;
    let height = hidden(Command::new(tool("ffprobe.exe")))
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-select_streams",
            "V:0",
            "-show_entries",
            "stream=height",
            "-of",
            "csv=p=0",
        ])
        .arg(&file)
        .output()
        .map_err(err)?;
    let h = String::from_utf8_lossy(&height.stdout)
        .trim()
        .parse::<u32>()
        .map_err(|_| "Soubor neobsahuje požadovanou stopu.")?;
    let limit = max.parse::<u32>().map_err(|_| "Neplatná volba.")?;
    if h <= limit {
        return Ok(file);
    }
    let sub = dir.join("scaled");
    fs::create_dir(&sub).map_err(err)?;
    let dest = sub.join(file.file_name().unwrap());
    let mut cmd = Command::new(tool("ffmpeg.exe"));
    cmd.args([
        "-hide_banner",
        "-nostdin",
        "-v",
        "error",
        "-n",
        "-protocol_whitelist",
        "file,pipe",
        "-i",
    ])
    .arg(&file)
    .args([
        "-map",
        "0:V:0",
        "-map",
        "0:a:0?",
        "-vf",
        &format!("scale=-2:{limit}"),
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-threads",
        "4",
        "-crf",
        "19",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "192k",
        "-movflags",
        "+faststart",
    ])
    .arg(&dest);
    run(cmd, dir, cancel)?;
    Ok(dest)
}

pub fn process(job: Job, output: &Path, cancel: &AtomicBool) -> Result<PathBuf> {
    let mut files = process_many(job, output, cancel)?;
    Ok(files.remove(0))
}

pub fn process_many(job: Job, output: &Path, cancel: &AtomicBool) -> Result<Vec<PathBuf>> {
    check(cancel)?;
    fs::create_dir_all(output).map_err(err)?;
    let tmp = tempfile::Builder::new()
        .prefix(".quant-")
        .tempdir_in(output)
        .map_err(err)?;
    let dir = tmp.path();
    let src = Path::new(&job.source);
    let opt = job.option.as_str();
    let kind = job.kind.as_str();
    if !ONLINE.contains(&kind) && kind != "qr" && (!src.is_absolute() || !src.is_file()) {
        return Err("Vyber existující místní soubor.".into());
    }
    let stem = src
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .take(80)
        .collect::<String>();
    let path = match kind {
        "fit" | "reframe" => crate::workshop::video(&job, dir, &stem, cancel)?,
        "mega" => crate::mega::convert(&job, dir, &stem, cancel)?,
        "paper" => crate::document::process(&job, dir, &stem, cancel)?,
        k if ONLINE.contains(&k) => download::fetch(&job, dir, cancel)?,
        k if extras::VIDEO.contains(&k) || extras::AUDIO.contains(&k) => {
            let ext = if extras::AUDIO.contains(&k) {
                "mp3"
            } else {
                "mp4"
            };
            let file = dir.join(format!("{stem} - {k}.{ext}"));
            run(ffmpeg(&job, &file)?, dir, cancel)?;
            file
        }
        k if extras::IMAGE.contains(&k) => {
            let ext = if k == "jpeg" { "jpg" } else { "png" };
            let file = dir.join(format!("{stem} - {k}.{ext}"));
            extras::picture(&job, &file)?;
            file
        }
        "frame" | "volume" => {
            let file = dir.join(if kind == "frame" {
                format!("{stem} - snimek.png")
            } else {
                format!("{stem} - hlasitost.mp3")
            });
            run(ffmpeg(&job, &file)?, dir, cancel)?;
            if kind == "frame" && !file.is_file() {
                return Err("Čas je za koncem videa. Zvol dřívější snímek.".into());
            }
            file
        }
        "gif" | "mute" => {
            let file = dir.join(if kind == "gif" {
                format!("{stem} - animace.gif")
            } else {
                format!("{stem} - bez zvuku.mp4")
            });
            run(ffmpeg(&job, &file)?, dir, cancel)?;
            file
        }
        "compress" | "extract" => {
            let file = if kind == "compress" {
                dir.join(format!("{stem} - mensi.mp4"))
            } else {
                if !["mp3", "wav", "flac"].contains(&opt) {
                    return Err("Neplatný formát.".into());
                }
                dir.join(format!("{stem} - zvuk.{opt}"))
            };
            run(ffmpeg(&job, &file)?, dir, cancel)?;
            file
        }
        "cutout" | "convert" | "resize" | "rotate" => {
            let img = pictures::read(src)?;
            let (img, tag, ext) = match kind {
                "rotate" => {
                    let rotated = match opt {
                        "left" => img.rotate270(),
                        "right" => img.rotate90(),
                        "half" => img.rotate180(),
                        "mirror" => img.fliph(),
                        _ => return Err("Neplatná volba.".into()),
                    };
                    (rotated, "otoceno", "png")
                }
                "cutout" => (
                    pictures::cutout(img, &tools().join("u2netp.onnx"))?,
                    "bez pozadi",
                    "png",
                ),
                "convert" if ["png", "jpg", "webp"].contains(&opt) => (img, "prevod", opt),
                "resize" => {
                    let edge = opt
                        .parse::<u32>()
                        .ok()
                        .filter(|n| (16..=8192).contains(n))
                        .ok_or("Zadej 16 až 8192 px.")?;
                    (pictures::resize(img, edge), "zmenseno", "png")
                }
                _ => return Err("Neplatný formát.".into()),
            };
            let file = dir.join(format!("{stem} - {tag}.{ext}"));
            check(cancel)?;
            pictures::save(img, &file, ext)?;
            file
        }
        "qr" => {
            let file = dir.join("QR kod.png");
            pictures::qr(&job.source)?.save(&file).map_err(err)?;
            file
        }
        _ => return Err("Neznámý nástroj.".into()),
    };
    check(cancel)?;
    let mut files = if path.is_dir() {
        let mut files = fs::read_dir(&path)
            .map_err(err)?
            .filter_map(std::result::Result::ok)
            .map(|entry| entry.path())
            .filter(|file| file.is_file())
            .collect::<Vec<_>>();
        files.sort_by(|a, b| {
            let page = |path: &Path| {
                let number = path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .rsplit('-')
                    .next()
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(u32::MAX);
                (number, path.file_name().unwrap_or_default().to_string_lossy().into_owned())
            };
            page(a).cmp(&page(b))
        });
        files
    } else {
        vec![path]
    };
    if files.is_empty() {
        return Err("Výsledek je prázdný.".into());
    }
    let mut published = Vec::with_capacity(files.len());
    for file in files.drain(..) {
        if fs::metadata(&file).map_err(err)?.len() == 0 {
            continue;
        }
        let output = output.join(subfolder(&file.file_name().unwrap_or_default().to_string_lossy()));
        fs::create_dir_all(&output).map_err(err)?;
        published.push(publish(&file, &output)?);
    }
    if published.is_empty() { Err("Výsledek je prázdný.".into()) } else { Ok(published) }
}

#[derive(Serialize, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub kind: &'static str,
    pub size: u64,
    pub modified: u64,
}

/// The output folder keeps one subfolder per kind of result.
pub const SUBFOLDERS: [&str; 8] = ["Clips", "Recordings", "Voice", "Videos", "Audio", "Images", "Documents", "Phone"];
pub fn subfolder(name: &str) -> &'static str {
    match library_kind(name) {
        Some("clip") => "Clips",
        Some("recording") => "Recordings",
        Some("voice") => "Voice",
        Some("video") => "Videos",
        Some("audio") => "Audio",
        Some("document") => "Documents",
        Some("image") if !name.ends_with(".gif") => "Images",
        Some(_) => "Videos",
        None => "Images",
    }
}
/// Moves QUANT media from older versions out of the root into the
/// subfolders. Only files QUANT named itself, the folder may hold other files.
pub fn tidy(folder: &Path) {
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        let ours = name.starts_with("QUANT ")
            || matches!(library_kind(&name), Some("clip" | "recording"));
        if ours && path.is_file() && library_kind(&name).is_some() {
            let name = e.file_name();
            let dir = folder.join(subfolder(&name.to_string_lossy()));
            if fs::create_dir_all(&dir).is_ok() && !dir.join(&name).exists() {
                let _ = crate::system::move_without_overwrite(&path, &dir.join(&name));
            }
        }
    }
}
/// True for files in the output folder or one of its subfolders.
fn in_library(folder: &Path, path: &Path) -> bool {
    path.parent()
        .is_some_and(|p| p == folder || p.parent() == Some(folder))
}
fn library_kind(name: &str) -> Option<&'static str> {
    let ext = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "mp4" | "mkv" | "mov" | "webm" | "avi"
            if name.starts_with("QUANT Clip")
                || name.starts_with("Quiver Clip")
                || name.starts_with("Vectra Clip")
                || name.starts_with("Vectra-Clip-") =>
        {
            "clip"
        }
        "mp4" | "mkv" | "mov" | "webm" | "avi"
            if name.starts_with("QUANT Recording")
                || name.starts_with("Quiver Recording")
                || name.starts_with("Vectra Recording")
                || name.starts_with("Vectra-Recording-") =>
        {
            "recording"
        }
        "mp4" | "mkv" | "mov" | "webm" | "avi" => "video",
        "wav" if name.starts_with("QUANT Voice") => "voice",
        "mp3" | "wav" | "flac" | "m4a" | "ogg" | "opus" | "aac" => "audio",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => "image",
        "pdf" | "txt" => "document",
        _ => return None,
    })
}
pub fn library(folder: &Path) -> Vec<Entry> {
    let dirs = std::iter::once(folder.to_owned())
        .chain(SUBFOLDERS.iter().map(|s| folder.join(s)));
    let mut list: Vec<Entry> = dirs
        .flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten())
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(|m| m.is_file())?;
            let name = e.file_name().to_string_lossy().into_owned();
            let kind = library_kind(&name)?;
            let modified = meta
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_millis() as u64;
            Some(Entry {
                path: e.path(),
                name,
                kind,
                size: meta.len(),
                modified,
            })
        })
        .collect();
    list.sort_by(|a, b| b.modified.cmp(&a.modified));
    list
}

pub fn trash_entry(
    folder: &Path,
    path: &Path,
    size: u64,
    modified: u64,
    cache: &Path,
) -> Result<()> {
    if !in_library(folder, path)
        || !path.is_absolute()
        || !path.is_file()
        || fs::symlink_metadata(path).map_err(err)?.is_symlink()
        || !library(folder)
            .iter()
            .any(|e| e.path == path && e.size == size && e.modified == modified)
    {
        return Err("Soubor se změnil nebo už není v knihovně. Obnov seznam.".into());
    }
    let thumb = thumbnail_path(path, cache)?;
    crate::system::trash(path)?;
    if thumb.is_file() {
        let _ = fs::remove_file(thumb);
    }
    Ok(())
}
fn thumbnail_path(file: &Path, cache: &Path) -> Result<PathBuf> {
    use std::hash::{Hash, Hasher};
    let meta = fs::metadata(file).map_err(err)?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (file, meta.len(), meta.modified().ok()).hash(&mut h);
    Ok(cache.join(format!("{:016x}.jpg", h.finish())))
}
pub fn thumbnail(file: &Path, cache: &Path) -> Result<PathBuf> {
    let thumb = thumbnail_path(file, cache)?;
    if thumb.is_file() {
        return Ok(thumb);
    }
    fs::create_dir_all(cache).map_err(err)?;
    let tmp = thumb.with_extension("tmp.jpg");
    for seek in ["1", "0"] {
        let ok = hidden(Command::new(tool("ffmpeg.exe")))
            .args([
                "-v",
                "error",
                "-y",
                "-nostdin",
                "-protocol_whitelist",
                "file",
                "-ss",
                seek,
                "-i",
            ])
            .arg(file)
            .args([
                "-frames:v",
                "1",
                "-vf",
                "scale=480:270:force_original_aspect_ratio=decrease",
                "-q:v",
                "4",
            ])
            .arg(&tmp)
            .status()
            .map_err(err)?
            .success();
        if ok && tmp.is_file() {
            fs::rename(&tmp, &thumb).map_err(err)?;
            return Ok(thumb);
        }
    }
    Err("Náhled se nepodařilo vytvořit.".into())
}

/// Stream copy, so the cut snaps to the nearest earlier keyframe (QUANT records one per second).
pub fn trim(file: &Path, start: f64, end: f64) -> Result<PathBuf> {
    if !(start >= 0.0 && end - start >= 0.5) {
        return Err("Konec výřezu musí být aspoň půl sekundy za začátkem.".into());
    }
    let folder = file.parent().ok_or("Soubor není dostupný.")?;
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let tmp = tempfile::Builder::new()
        .prefix(".quant-")
        .tempdir_in(folder)
        .map_err(err)?;
    let out = tmp.path().join(format!("{stem} (výřez).{ext}"));
    let mut cmd = hidden(Command::new(tool("ffmpeg.exe")));
    cmd.args([
        "-v",
        "error",
        "-ss",
        &format!("{start:.3}"),
        "-to",
        &format!("{end:.3}"),
        "-i",
    ])
    .arg(file)
    .args(["-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero"]);
    if ext.eq_ignore_ascii_case("mp4") {
        cmd.args(["-movflags", "+faststart"]);
    }
    cmd.arg(&out);
    run(cmd, tmp.path(), &AtomicBool::new(false))?;
    publish(&out, folder)
}

pub fn rename_entry(folder: &Path, entry: &Entry, name: &str, cache: &Path) -> Result<PathBuf> {
    let ext = entry
        .path
        .extension()
        .and_then(|s| s.to_str())
        .ok_or("invalidName")?;
    let name = name.trim();
    let stem = match name.rsplit_once('.') {
        Some((s, x)) if x.eq_ignore_ascii_case(ext) => s,
        _ => name,
    };
    let base = stem
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    if stem.is_empty()
        || stem.ends_with(['.', ' '])
        || stem
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        || stem.encode_utf16().count() + 1 + ext.len() > 255
        || matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.as_bytes()[3].is_ascii_digit())
    {
        return Err("invalidName".into());
    }
    if !in_library(folder, &entry.path)
        || !folder.is_absolute()
        || entry.path.is_symlink()
        || !library(folder)
            .iter()
            .any(|e| e.path == entry.path && e.size == entry.size && e.modified == entry.modified)
    {
        return Err("missing".into());
    }
    let target = entry.path.with_file_name(format!("{stem}.{ext}"));
    if target == entry.path {
        return Ok(target);
    }
    let old = thumbnail_path(&entry.path, cache)?;
    crate::system::move_without_overwrite(&entry.path, &target)?;
    if old.is_file() {
        let _ = fs::remove_file(old);
    }
    Ok(target)
}

#[test]
fn rename_preserves_files() {
    let d = tempfile::tempdir().unwrap();
    let folder = d.path();
    let old = folder.join("a.mp4");
    fs::write(&old, b"a").unwrap();
    let entry = library(folder).pop().unwrap();
    fs::write(folder.join("b.mp4"), b"b").unwrap();
    for invalid in ["", "../x", "x\\y", "b", "a:stream", "CON", "com1.txt", ".."] {
        assert!(rename_entry(folder, &entry, invalid, folder).is_err());
    }
    assert_eq!(fs::read(folder.join("b.mp4")).unwrap(), b"b");
    let new = rename_entry(folder, &entry, "Nový klip.mp4", folder).unwrap();
    assert_eq!(new, folder.join("Nový klip.mp4"));
    assert_eq!(fs::read(new).unwrap(), b"a");
    assert!(!old.exists());
}
