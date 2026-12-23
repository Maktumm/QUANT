use crate::engine::{Job, Result, err, run, tool};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
};

const IMAGE_INPUT: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "bmp", "tiff", "tif", "ico", "avif", "tga", "ppm",
    "pgm", "pbm", "jfif", "jpe", "apng",
];

fn command(names: &[&str]) -> Result<Command> {
    for name in names {
        let path = tool(name);
        if path.is_file() {
            return Ok(Command::new(path));
        }
        let program_roots = [
            std::env::var_os("ProgramFiles").map(PathBuf::from),
            std::env::var_os("ProgramFiles(x86)").map(PathBuf::from),
        ];
        for root in program_roots.into_iter().flatten() {
            let candidates = match *name {
                "soffice.exe" | "libreoffice.exe" => vec![root.join("LibreOffice/program").join(name)],
                "pdftoppm.exe" => vec![
                    root.join("Poppler/Library/bin/pdftoppm.exe"),
                    root.join("poppler/bin/pdftoppm.exe"),
                ],
                "gswin64c.exe" => fs::read_dir(root.join("gs"))
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| entry.path().join("bin/gswin64c.exe"))
                    .collect(),
                _ => Vec::new(),
            };
            if let Some(candidate) = candidates.into_iter().find(|candidate| candidate.is_file()) {
                return Ok(Command::new(candidate));
            }
        }
        for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Ok(Command::new(candidate));
            }
        }
    }
    Err(format!(
        "Required document tool not found: {}. Install it and add it to PATH.",
        names.join(" / ")
    ))
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(std::sync::atomic::Ordering::SeqCst) {
        Err("Cancelled".into())
    } else {
        Ok(())
    }
}

/// Export an entire Office batch through one LibreOffice process to avoid a
/// process startup for every file. Inputs and results stay on disk locally.
pub fn office_batch(
    sources: &[PathBuf],
    output: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<PathBuf>> {
    if sources.is_empty() {
        return Ok(Vec::new());
    }
    fs::create_dir_all(output).map_err(err)?;
    let tmp = tempfile::Builder::new().prefix(".quant-doc-").tempdir_in(output).map_err(err)?;
    let mut cmd = command(&["soffice.exe", "libreoffice.exe"])?;
    cmd.args(["--headless", "--convert-to", "pdf", "--outdir"])
        .arg(tmp.path())
        .args(sources);
    run(cmd, tmp.path(), cancel)?;
    let mut paths = Vec::with_capacity(sources.len());
    for src in sources {
        check_cancel(cancel)?;
        let name = src.file_stem().unwrap_or_default().to_string_lossy();
        let pdf = tmp.path().join(format!("{name}.pdf"));
        if !pdf.is_file() {
            return Err(format!(
                "LibreOffice did not convert {}.",
                src.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
        let target = output.join(crate::engine::subfolder(&pdf.file_name().unwrap_or_default().to_string_lossy()));
        fs::create_dir_all(&target).map_err(err)?;
        paths.push(crate::engine::publish(&pdf, &target)?);
    }
    Ok(paths)
}

pub fn process(job: &Job, dir: &Path, stem: &str, cancel: &AtomicBool) -> Result<PathBuf> {
    check_cancel(cancel)?;
    let src = Path::new(&job.source);
    let ext = src.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    match job.option.as_str() {
        "to-pdf" if IMAGE_INPUT.contains(&ext.as_str()) => {
            let generated = crate::mega::convert(
                &Job { kind: "mega".into(), source: job.source.clone(), option: "pdf:normal".into() },
                dir,
                stem,
                cancel,
            )?;
            let dest = dir.join(format!("{stem}.pdf"));
            fs::rename(generated, &dest).map_err(err)?;
            Ok(dest)
        }
        "to-pdf"
            if matches!(
                ext.as_str(),
                "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
            ) =>
        {
            let mut cmd = command(&["soffice.exe", "libreoffice.exe"])?;
            cmd.args(["--headless", "--convert-to", "pdf", "--outdir"])
                .arg(dir)
                .arg(src);
            run(cmd, dir, cancel)?;
            let dest = dir.join(format!("{stem}.pdf"));
            if dest.is_file() {
                Ok(dest)
            } else {
                Err("LibreOffice did not create a PDF file.".into())
            }
        }
        "pdf-png" => {
            let pages = dir.join(format!("{stem} - pages"));
            fs::create_dir_all(&pages).map_err(err)?;
            let mut cmd = command(&["pdftoppm.exe"])?;
            cmd.args(["-png", "-scale-to", "2400"])
                .arg(src)
                .arg(pages.join("page"));
            run(cmd, dir, cancel)?;
            if fs::read_dir(&pages).map_err(err)?.next().is_none() {
                return Err("PDF has no pages to export.".into());
            }
            Ok(pages)
        }
        "compress-pdf" => {
            let dest = dir.join(format!("{stem} - compressed.pdf"));
            let mut cmd = command(&["gswin64c.exe"])?;
            cmd.args(["-sDEVICE=pdfwrite", "-dCompatibilityLevel=1.7", "-dPDFSETTINGS=/ebook", "-dNOPAUSE", "-dBATCH", "-dSAFER"])
                .arg(format!("-sOutputFile={}", dest.display()))
                .arg(src);
            run(cmd, dir, cancel)?;
            if dest.is_file() {
                Ok(dest)
            } else {
                Err("PDF compression did not create an output file.".into())
            }
        }
        "ocr-pdf" => {
            let page_dir = dir.join("ocr-pages");
            fs::create_dir_all(&page_dir).map_err(err)?;
            let mut cmd = command(&["pdftoppm.exe"])?;
            cmd.args(["-png", "-scale-to", "2200", "-gray"])
                .arg(src)
                .arg(page_dir.join("page"));
            run(cmd, dir, cancel)?;
            let mut pages = fs::read_dir(&page_dir)
                .map_err(err)?
                .filter_map(std::result::Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("png")))
                .collect::<Vec<_>>();
            pages.sort_by(|a, b| {
                let number = |path: &Path| {
                    path.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .rsplit('-')
                        .next()
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(u32::MAX)
                };
                number(a).cmp(&number(b))
            });
            if pages.is_empty() {
                return Err("PDF has no pages to read.".into());
            }
            let engine = ocr_engine()?;
            let mut text = String::new();
            for (index, page) in pages.iter().enumerate() {
                check_cancel(cancel)?;
                let recognized = ocr_image(page, &engine)?;
                if index > 0 {
                    text.push_str("\n\n");
                }
                text.push_str(&format!("--- Page {} ---\n{}", index + 1, recognized.trim()));
                let _ = fs::remove_file(page);
            }
            let dest = dir.join(format!("{stem} - OCR.txt"));
            fs::write(&dest, text).map_err(err)?;
            Ok(dest)
        }
        _ => Err("Unsupported document action.".into()),
    }
}

fn ocr_engine() -> Result<windows::Media::Ocr::OcrEngine> {
    windows::Media::Ocr::OcrEngine::TryCreateFromUserProfileLanguages().map_err(err)
}

fn ocr_image(path: &Path, engine: &windows::Media::Ocr::OcrEngine) -> Result<String> {
    use windows::{
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Storage::Streams::DataWriter,
    };
    let image = image::open(path).map_err(err)?.to_rgb8();
    let (width, height) = image.dimensions();
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);
    for pixel in image.pixels() {
        bytes.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
    }
    let writer = DataWriter::new().map_err(err)?;
    writer.WriteBytes(&bytes).map_err(err)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer().map_err(err)?, BitmapPixelFormat::Bgra8, width as _, height as _,
    )
    .map_err(err)?;
    let result = engine.RecognizeAsync(&bitmap).map_err(err)?.join().map_err(err)?;
    let lines = result.Lines().map_err(err)?;
    let mut text = Vec::new();
    for index in 0..lines.Size().map_err(err)? {
        text.push(lines.GetAt(index).map_err(err)?.Text().map_err(err)?.to_string());
    }
    Ok(text.join("\n"))
}
