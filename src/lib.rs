pub mod workshop;
mod split;
pub mod engine;
pub mod extras;
pub mod mega;
pub mod netcheck;
pub mod document;
mod pictures;
pub mod system;

#[cfg(test)]
mod tests {
    use crate::engine::{Job, process};
    use std::{path::Path, sync::atomic::AtomicBool};
    fn run(kind: &str, source: &str, option: &str, dir: &Path) -> std::path::PathBuf {
        let file = process(
            Job {
                kind: kind.into(),
                source: source.into(),
                option: option.into(),
            },
            dir,
            &AtomicBool::new(false),
        )
        .unwrap();
        println!("{}", file.display());
        assert!(file.is_file());
        file
    }
    #[test]
    fn exact_finder_pixels() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("barvy č. 1.png");
        let mut bytes = vec![
            0, 255, 1, 255, 7, 63, 149, 128, 233, 56, 112, 0, 0, 0, 0, 255, 12, 13, 14, 1, 255,
            255, 255, 255,
        ];
        image::RgbaImage::from_raw(3, 2, bytes.clone())
            .unwrap()
            .save(&file)
            .unwrap();
        bytes.extend(3u32.to_le_bytes());
        bytes.extend(2u32.to_le_bytes());
        assert_eq!(crate::engine::finder_pixels(&file).unwrap(), bytes);
        std::fs::write(&file, b"broken").unwrap();
        assert!(crate::engine::finder_pixels(&file).is_err());
    }
    #[test]
    fn pictures() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let img = run("qr", "Příliš žluťoučký kůň", "", d);
        let src = img.to_str().unwrap();
        assert_ne!(img, run("qr", "Test", "", d));
        for opt in ["jpg", "webp", "png"] {
            let path = run("convert", src, opt, d);
            assert!(image::open(path).unwrap().width() > 800);
        }
        let resized = run("resize", src, "200", d);
        assert_eq!(image::open(resized).unwrap().width(), 200);
        let logo = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/mark.png");
        let photo = d.join("objekt.png");
        let mut white = image::RgbaImage::from_pixel(350, 300, image::Rgba([255, 255, 255, 255]));
        let mut shape = image::open(logo).unwrap().to_rgba8();
        assert_eq!(shape.get_pixel(0, 0)[3], 0);
        assert_eq!(shape.get_pixel(64, 64)[3], 255);
        for p in shape.pixels_mut() {
            p.0[..3].copy_from_slice(&[50, 80, 110]);
        }
        image::imageops::overlay(&mut white, &shape, 111, 86);
        white.save(&photo).unwrap();
        for action in ["left", "right", "half", "mirror"] {
            let rotated = run("rotate", photo.to_str().unwrap(), action, d);
            let dimensions = image::image_dimensions(rotated).unwrap();
            assert_eq!(
                dimensions,
                if matches!(action, "left" | "right") {
                    (300, 350)
                } else {
                    (350, 300)
                }
            );
        }
        for _ in 0..2 {
            let cut = run("cutout", photo.to_str().unwrap(), "", d);
            let out = image::open(cut).unwrap().into_rgba8();
            assert!(out.get_pixel(0, 0)[3] < 50);
            assert!(out.get_pixel(175, 120)[3] > 180);
        }
    }
    #[test]
    fn more_tools() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let video = d.join("test video.mp4");
        clip(&video, 2);
        let src = video.to_str().unwrap();
        for (kind, opt) in [
            ("speed", "double"),
            ("fps", "24"),
            ("vsize", "480"),
            ("turn", "right"),
            ("vcrop", "square"),
            ("repeat", "2"),
            ("mp4", ""),
            ("normalize", "16"),
            ("denoise", "12"),
            ("mono", "mix"),
            ("tempo", "fast"),
            ("bass", "3"),
            ("fade", "1"),
            ("silence", "40"),
        ] {
            let out = run(kind, src, opt, d);
            let probe = crate::engine::hidden(std::process::Command::new(crate::engine::tool(
                "ffprobe.exe",
            )))
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_name,width,height,r_frame_rate:format=duration",
                "-of",
                "json",
            ])
            .arg(&out)
            .output()
            .unwrap();
            let info: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
            let streams = &info["streams"];
            if crate::extras::VIDEO.contains(&kind) {
                assert_eq!(streams[0]["codec_name"], "h264");
                assert_eq!(streams[1]["codec_name"], "aac");
                match kind {
                    "turn" => assert_eq!(streams[0]["width"], 240),
                    "vcrop" => assert_eq!(streams[0]["height"], streams[0]["width"]),
                    "vsize" => assert_eq!(streams[0]["height"], 480),
                    "fps" => assert_eq!(streams[0]["r_frame_rate"], "24/1"),
                    _ => (),
                }
            } else {
                assert_eq!(streams[0]["codec_name"], "mp3");
            }
            let secs = info["format"]["duration"]
                .as_str()
                .unwrap()
                .parse::<f64>()
                .unwrap();
            let expected = match kind {
                "repeat" => 4.,
                "speed" => 1.,
                "tempo" => 1.33,
                _ => 2.,
            };
            assert!((secs - expected).abs() < 0.25, "{kind} {secs}");
        }
        let silent = run("mute", src, "", d);
        run("speed", silent.to_str().unwrap(), "slow", d);
        let frame = run("frame", src, "0", d);
        for (kind, opt) in [
            ("crop", "square"),
            ("effects", "gray"),
            ("blur", "2"),
            ("jpeg", "75"),
            ("pixel", "12"),
            ("sharpen", "2"),
            ("avatar", "256"),
            ("border", "8"),
        ] {
            let out = run(kind, frame.to_str().unwrap(), opt, d);
            let pic = image::open(out).unwrap();
            assert_eq!(
                pic.width(),
                match kind {
                    "crop" => 240,
                    "avatar" => 256,
                    "border" => 336,
                    _ => 320,
                }
            );
            if kind == "avatar" {
                assert_eq!(pic.to_rgba8().get_pixel(0, 0)[3], 0);
            }
        }
    }
    #[test]
    fn media() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let path = d.join("příliš dlouhý název & mezery.mp4");
        assert!(
            crate::engine::hidden(std::process::Command::new(crate::engine::tool(
                "ffmpeg.exe"
            )))
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x240:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=duration=1",
                "-c:v",
                "libx264",
                "-c:a",
                "aac"
            ])
            .arg(&path)
            .status()
            .unwrap()
            .success()
        );
        let src = path.to_str().unwrap();
        let frame = run("frame", src, "0.5", d);
        assert_eq!(image::image_dimensions(frame).unwrap(), (320, 240));
        let volume = run("volume", src, "150", d);
        let probe = crate::engine::hidden(std::process::Command::new(crate::engine::tool(
            "ffprobe.exe",
        )))
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name",
            "-of",
            "csv=p=0",
        ])
        .arg(volume)
        .output()
        .unwrap();
        assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "mp3");
        let gif = run("gif", src, "3", d);
        assert!(std::fs::read(gif).unwrap().starts_with(b"GIF8"));
        let mute = run("mute", src, "", d);
        let probe = crate::engine::hidden(std::process::Command::new(crate::engine::tool(
            "ffprobe.exe",
        )))
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "csv=p=0",
        ])
        .arg(mute)
        .output()
        .unwrap();
        assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "video");
        for (kind, opt) in [
            ("compress", "28"),
            ("extract", "mp3"),
            ("extract", "wav"),
            ("extract", "flac"),
        ] {
            let out = run(kind, src, opt, d);
            assert!(
                crate::engine::hidden(std::process::Command::new(crate::engine::tool(
                    "ffprobe.exe"
                )))
                .args(["-loglevel", "error", "-show_entries", "stream=codec_name"])
                .arg(out)
                .status()
                .unwrap()
                .success()
            )
        }
    }
    #[cfg(windows)]
    #[test]
    fn bundled_tools_are_preferred() {
        for name in [
            "ffmpeg.exe",
            "ffprobe.exe",
            "node.exe",
            "yt-dlp.exe",
            "onnxruntime.dll",
        ] {
            let p = crate::engine::tool(name);
            assert!(p.is_absolute() && p.is_file(), "{}", p.display());
        }
        assert_eq!(crate::engine::tool("missing.exe"), Path::new("missing.exe"));
    }
    fn clip(path: &Path, secs: u32) {
        assert!(
            crate::engine::hidden(std::process::Command::new(crate::engine::tool(
                "ffmpeg.exe"
            )))
            .args(["-loglevel", "error", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size=320x240:rate=30:duration={secs}"))
            .args(["-f", "lavfi", "-i"])
            .arg(format!("sine=duration={secs}"))
            .args(["-c:v", "libx264", "-g", "30", "-c:a", "aac"])
            .arg(path)
            .status()
            .unwrap()
            .success()
        );
    }
    #[test]
    fn output_sorts_into_subfolders() {
        use crate::engine::{library, publish, tidy, trash_entry};
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        for f in ["QUANT Clip 1.mp4", "Quiver Recording 1.mp4", "QUANT Voice 1.wav", "holiday.mp4"] {
            std::fs::write(root.join(f), b"x").unwrap();
        }
        tidy(root);
        assert!(root.join("Clips/QUANT Clip 1.mp4").is_file());
        assert!(root.join("Recordings/Quiver Recording 1.mp4").is_file());
        assert!(root.join("Voice/QUANT Voice 1.wav").is_file());
        // Files QUANT did not name stay where the user put them.
        assert!(root.join("holiday.mp4").is_file());
        let tmp = tempfile::tempdir().unwrap();
        let made = tmp.path().join("song - zvuk.mp3");
        std::fs::write(&made, b"y").unwrap();
        std::fs::create_dir(root.join("Audio")).unwrap();
        publish(&made, &root.join("Audio")).unwrap();
        let list = library(root);
        assert_eq!(list.len(), 5);
        assert!(list.iter().any(|e| e.kind == "voice"));
        let e = list.iter().find(|e| e.kind == "clip").unwrap();
        trash_entry(root, &e.path, e.size, e.modified, &root.join("cache")).unwrap();
        assert!(!root.join("Clips/QUANT Clip 1.mp4").exists());
    }
    #[test]
    fn branded_media_keeps_old_clips() {
        let d = tempfile::tempdir().unwrap();
        for (f, kind) in [
            ("QUANT Clip 1.mp4", "clip"),
            ("Quiver Clip 1.mp4", "clip"),
            ("Quiver Recording 1.mp4", "recording"),
            ("QUANT Recording 1.mkv", "recording"),
            ("Vectra Clip 1.mp4", "clip"),
        ] {
            std::fs::write(d.path().join(f), b"x").unwrap();
            assert!(
                crate::engine::library(d.path())
                    .iter()
                    .any(|e| e.name == f && e.kind == kind)
            );
        }
    }
    #[test]
    fn library_lists_media_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        for (name, body) in [
            ("Vectra Clip 2026-01-01 10-00-00.mp4", "a"),
            ("song.mp3", "b"),
            ("notes.txt", "c"),
            ("x.mp4.part", "d"),
        ] {
            std::fs::write(d.join(name), body).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::fs::create_dir(d.join(".vectra-tmp")).unwrap();
        std::fs::write(d.join("Vectra Recording 2026-01-01 11-00-00.mkv"), "e").unwrap();
        let list = crate::engine::library(d);
        let names: Vec<_> = list.iter().map(|e| (e.name.as_str(), e.kind)).collect();
        assert_eq!(
            names,
            [
                ("Vectra Recording 2026-01-01 11-00-00.mkv", "recording"),
                ("notes.txt", "document"),
                ("song.mp3", "audio"),
                ("Vectra Clip 2026-01-01 10-00-00.mp4", "clip")
            ]
        );
    }
    #[test]
    fn thumbnail_is_cached_and_trim_cuts() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let video = d.join("Vectra Clip 2026-01-01 10-00-00.mp4");
        clip(&video, 6);
        let cache = d.join("cache");
        let thumb = crate::engine::thumbnail(&video, &cache).unwrap();
        assert!(image::open(&thumb).unwrap().width() > 100);
        let stamp = std::fs::metadata(&thumb).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(crate::engine::thumbnail(&video, &cache).unwrap(), thumb);
        assert_eq!(
            std::fs::metadata(&thumb).unwrap().modified().unwrap(),
            stamp
        );
        let cut = crate::engine::trim(&video, 2.0, 4.0).unwrap();
        assert_ne!(cut, video);
        assert_eq!(cut.parent(), video.parent());
        let out = crate::engine::hidden(std::process::Command::new(crate::engine::tool(
            "ffprobe.exe",
        )))
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type",
            "-of",
            "csv=p=0",
        ])
        .arg(&cut)
        .output()
        .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("video") && text.contains("audio"), "{text}");
        let secs: f64 = text.lines().last().unwrap().trim().parse().unwrap();
        assert!((1.5..=3.2).contains(&secs), "{secs}");
        assert!(crate::engine::trim(&video, 4.0, 2.0).is_err());
    }
    #[cfg(not(windows))]
    #[test]
    #[ignore = "Opens the desktop's file manager; set QUANT_SHOW to a file"]
    fn show_in_file_manager() {
        let file = std::env::var_os("QUANT_SHOW").unwrap();
        crate::system::explore(Path::new(&file), true).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(3));
    }

    #[test]
    fn autostart_entry_and_trash() {
        use crate::system::*;
        let test_name = format!("VectraSelfTest-{}", std::process::id());
        let name = test_name.as_str();
        assert_eq!(autostart(name), None);
        set_autostart(name, Some("\"C:\\x y\\Vectra.exe\" --autostart")).unwrap();
        assert_eq!(
            autostart(name).as_deref(),
            Some("\"C:\\x y\\Vectra.exe\" --autostart")
        );
        set_autostart(name, None).unwrap();
        assert_eq!(autostart(name), None);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("koš test.txt");
        std::fs::write(&file, "x").unwrap();
        trash(&file).unwrap();
        assert!(!file.exists());
    }
    #[test]
    fn recycle_mixed_windows_separators() {
        let d = tempfile::tempdir().unwrap();
        let folder = d.path().join("Downloads/Vectra");
        std::fs::create_dir_all(&folder).unwrap();
        let f = folder.join("QUANT Clip č. 2.mp4");
        std::fs::write(&f, b"disposable test").unwrap();
        let e = crate::engine::library(&folder).pop().unwrap();
        crate::engine::trash_entry(
            &folder,
            &e.path,
            e.size,
            e.modified,
            &d.path().join("cache"),
        )
        .unwrap();
        assert!(!f.exists());
    }
    #[test]
    fn delete_only_confirmed_media() {
        use crate::engine::{library, trash_entry};
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let clip = d.join("Vectra-Clip-123.mp4");
        let text = d.join("notes.txt");
        std::fs::write(&clip, b"Test clip for recycling only").unwrap();
        std::fs::write(&text, b"untouched").unwrap();
        let e = library(d).into_iter().find(|e| e.name == "Vectra-Clip-123.mp4").unwrap();
        assert_eq!(e.kind, "clip");
        let cache = d.join("thumbs");
        assert!(trash_entry(d, &text, e.size, e.modified, &cache).is_err());
        assert!(trash_entry(&cache, &clip, e.size, e.modified, &cache).is_err());
        assert!(trash_entry(d, &clip, e.size + 1, e.modified, &cache).is_err());
        assert!(clip.exists());
        trash_entry(d, &clip, e.size, e.modified, &cache).unwrap();
        assert!(!clip.exists() && text.exists());
    }
    #[test]
    fn invalid() {
        for (kind, source) in [
            (
                "ytvideo",
                "https://www.youtube.com.evil.example/watch?v=aqz-KE-bpKQ",
            ),
            ("ytaudio", "https://example.com/"),
            ("qr", " "),
        ] {
            let dir = tempfile::tempdir().unwrap();
            assert!(
                process(
                    Job {
                        kind: kind.into(),
                        source: source.into(),
                        option: if kind == "ytvideo" { "720" } else { "128" }.into()
                    },
                    dir.path(),
                    &AtomicBool::new(false)
                )
                .is_err()
            )
        }
    }
    #[test]
    #[ignore = "Uses public extractor test fixtures from yt-dlp"]
    fn additional_public_clips() {
        check_clips(&[
            ("streamable", "https://streamable.com/moo"),
            ("twitter", "https://x.com/UltimaShadowX/status/1577719286659006464"),
            ("dailymotion", "https://www.dailymotion.com/video/x5kesuj"),
        ]);
    }
    #[test]
    #[ignore = "Uses public extractor test fixtures from yt-dlp"]
    fn public_clips() {
        check_clips(&[
            (
                "kick",
                "https://kick.com/spreen/clips/clip_01J8RGZRKHXHXXKJEHGRM932A5",
            ),
            ("twitch", "https://clips.twitch.tv/FaintLightGullWholeWheat"),
            (
                "tiktok",
                "https://www.tiktok.com/@cookierun_dev/video/7039716639834656002",
            ),
        ]);
    }
    fn check_clips(clips: &[(&str, &str)]) {
        let dir = tempfile::tempdir().unwrap();
        let mut errors = Vec::new();
        for &(site, url) in clips {
            for (mode, option) in [("video", "720"), ("audio", "192")] {
                let kind = format!("{site}{mode}");
                let result = process(
                    Job {
                        kind: kind.clone(),
                        source: url.into(),
                        option: option.into(),
                    },
                    dir.path(),
                    &AtomicBool::new(false),
                );
                match result {
                    Ok(path) => {
                        let probe = crate::engine::hidden(std::process::Command::new(
                            crate::engine::tool("ffprobe.exe"),
                        ))
                        .args([
                            "-v",
                            "error",
                            "-show_entries",
                            "stream=codec_type,codec_name,height:format=duration",
                            "-of",
                            "json",
                        ])
                        .arg(path)
                        .output()
                        .unwrap();
                        let info: serde_json::Value =
                            serde_json::from_slice(&probe.stdout).unwrap();
                        let streams = info["streams"].as_array().unwrap();
                        let track = streams.iter().find(|s| s["codec_type"] == mode)
                            .expect("requested media track");
                        if mode == "audio" {
                            assert_eq!(track["codec_name"], "mp3");
                        } else if site != "tiktok" {
                            assert!(track["height"].as_u64().unwrap() <= 720);
                            assert!(streams.iter().any(|s| s["codec_type"] == "audio"));
                        }
                        let length = info["format"]["duration"]
                            .as_str()
                            .unwrap()
                            .parse::<f64>()
                            .unwrap();
                        assert!(length > 1.);
                        println!("{kind} {length}s OK");
                    }
                    Err(e) => errors.push((kind, e)),
                }
            }
        }
        assert!(errors.is_empty(), "{errors:?}");
    }
    #[test]
    #[ignore = "Uses a public Blender film on YouTube"]
    fn youtube() {
        let dir = tempfile::tempdir().unwrap();
        for (kind, opt) in [("ytvideo", "360"), ("ytaudio", "128")] {
            let out = run(kind, "https://youtu.be/aqz-KE-bpKQ", opt, dir.path());
            assert!(
                crate::engine::hidden(std::process::Command::new(crate::engine::tool(
                    "ffprobe.exe"
                )))
                .args([
                    "-loglevel",
                    "error",
                    "-show_entries",
                    "stream=codec_name,duration"
                ])
                .arg(out)
                .status()
                .unwrap()
                .success()
            )
        }
    }
}
