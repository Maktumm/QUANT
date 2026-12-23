use super::*;
const URL_CHARS: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'~')
    .remove(b'_')
    .remove(b'!')
    .remove(b'(')
    .remove(b')')
    .remove(b'*')
    .remove(39);
use base64::{Engine, engine::general_purpose::STANDARD};
use layout::*;
use rand::{Rng, rngs::OsRng, seq::SliceRandom};
#[derive(Default)]
pub struct Form {
    started: bool,
    copied: Option<Instant>,
    frame: FramePreview,
    input: String,
    files: Vec<PathBuf>,
    output: String,
    mode: String,
    n: f64,
    photo: Option<Photo>,
    col: Option<[[u8; 3]; 2]>,
    quality: String,
    angle: i32,
}
struct Photo {
    texture: TextureHandle,
    pixels: image::RgbaImage,
    colors: Vec<[u8; 3]>,
    xy: (u32, u32),
    lens: Lens,
}
#[derive(Default)]
pub struct Clock {
    since: Option<Instant>,
    elapsed: Duration,
    laps: Vec<String>,
    mins: u64,
}
fn paint([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}
fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}
fn rgb(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() == 6 && s.is_ascii() {
        let x = u32::from_str_radix(s, 16).ok()?;
        Some([(x >> 16) as _, (x >> 8) as _, x as _])
    } else {
        s.trim_start_matches("rgb(")
            .trim_end_matches(')')
            .split(',')
            .map(|x| x.trim().parse::<u8>())
            .collect::<std::result::Result<Vec<_>, _>>()
            .ok()?
            .try_into()
            .ok()
    }
}
fn format_color([r, g, b]: [u8; 3]) -> String {
    format!("{} · rgb({r}, {g}, {b})", hex([r, g, b]))
}
fn lum(col: [u8; 3]) -> f32 {
    col.iter()
        .zip([0.2126, 0.7152, 0.0722])
        .map(|(x, w)| {
            let y = *x as f32 / 255.;
            w * if y <= 0.04045 {
                y / 12.92
            } else {
                ((y + 0.055) / 1.055).powf(2.4)
            }
        })
        .sum()
}
/// Changes only the whitespace of valid JSON, so key order and long numbers stay as written.
fn format_json(s: &str, pretty: bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0usize;
    let (mut text, mut escaped) = (false, false);
    let line = |out: &mut String, depth: usize| {
        if pretty {
            out.push('\n');
            out.extend(std::iter::repeat_n("  ", depth));
        }
    };
    for c in s.chars() {
        if text {
            out.push(c);
            text = escaped || c != '"';
            escaped = !escaped && c == '\\';
            continue;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        if matches!(c, '}' | ']') {
            depth = depth.saturating_sub(1);
            if !out.ends_with(['{', '[']) {
                line(&mut out, depth);
            }
        } else if out.ends_with(['{', '[']) {
            line(&mut out, depth);
        }
        out.push(c);
        match c {
            '"' => text = true,
            '{' | '[' => depth += 1,
            ',' => line(&mut out, depth),
            ':' if pretty => out.push(' '),
            _ => {}
        }
    }
    out
}
fn transform(id: &str, s: &str, m: &str, n: f64, en: bool) -> Option<String> {
    let mut lines: Vec<_> = s.lines().map(str::trim).filter(|s| !s.is_empty()).collect();
    let value = || {
        s.trim()
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
    };
    Some(match id {
        "count" => format!(
            "{} {} · {} {} · {} {}",
            s.chars().count(),
            tr(en, "znaků", "characters"),
            s.split_whitespace().count(),
            tr(en, "slov", "words"),
            if s.is_empty() {
                0
            } else {
                1 + s.matches('\n').count()
            },
            tr(
                en,
                "řádků",
                if !s.is_empty() && !s.contains('\n') {
                    "line"
                } else {
                    "lines"
                }
            )
        ),
        "case" => match m {
            "ABC" => s.to_uppercase(),
            "abc" => s.to_lowercase(),
            _ => {
                let mut start = true;
                s.to_lowercase()
                    .chars()
                    .map(|c| {
                        let a = if start {
                            c.to_uppercase().collect::<String>()
                        } else {
                            c.to_string()
                        };
                        // An apostrophe inside a word does not start a new one.
                        if !matches!(c, '\'' | '’') {
                            start = !c.is_alphanumeric();
                        }
                        a
                    })
                    .collect()
            }
        },
        "lines" => {
            if m == "Unique" {
                let mut seen = HashSet::new();
                lines.retain(|v| seen.insert(*v))
            } else if m == "Sort" {
                lines.sort()
            }
            lines.join("\n")
        }
        "json" => {
            serde_json::from_str::<serde::de::IgnoredAny>(s).ok()?;
            format_json(s, m != "Minify")
        }
        "b64" => {
            if m == "Decode" {
                String::from_utf8(STANDARD.decode(s.trim()).ok()?).ok()?
            } else {
                STANDARD.encode(s.as_bytes())
            }
        }
        "urlencode" => {
            if m == "Decode" {
                percent_encoding::percent_decode_str(s)
                    .decode_utf8()
                    .ok()?
                    .into_owned()
            } else {
                percent_encoding::utf8_percent_encode(s, URL_CHARS).to_string()
            }
        }
        "password" => {
            let dict = if m == "ABC123" {
                "abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789"
            } else {
                "abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789!@#$%&*-_+=?"
            };
            (0..n as usize)
                .map(|_| dict.as_bytes()[OsRng.gen_range(0..dict.len())] as char)
                .collect()
        }
        "uuid" => (0..n as usize)
            .map(|_| uuid::Uuid::new_v4().to_string())
            .collect::<Vec<_>>()
            .join("\n"),
        "color" => format_color(rgb(s)?),
        "epoch" => {
            let d = if let Ok(z) = s.parse::<i64>() {
                chrono::DateTime::from_timestamp_millis(if s.trim_start_matches('-').len() > 10 {
                    z
                } else {
                    z * 1000
                })?
            } else {
                chrono::DateTime::parse_from_rfc3339(s).ok()?.to_utc()
            };
            format!(
                "{} · {} s\n{}",
                d.with_timezone(&chrono::Local).format("%d.%m.%Y %T"),
                d.timestamp(),
                d.to_rfc3339()
            )
        }
        "units" => {
            let units = ["B", "KB", "MB", "GB", "TB"];
            let x = value()? * 1000_f64.powi(units.iter().position(|u| *u == m)? as i32);
            if x < 0. {
                return None;
            }
            units
                .iter()
                .enumerate()
                .map(|(i, u)| format!("{} {u}", x / 1000_f64.powi(i as i32)))
                .collect::<Vec<_>>()
                .join("\n")
        }
        "percent" => {
            let x = value()?;
            let y = x * n / 100.;
            format!(
                "{n} % → {y}\n{} → {}\n{} → {}",
                tr(en, "Po slevě", "Discounted"),
                x - y,
                tr(en, "Po zvýšení", "Increased"),
                x + y
            )
        }
        "draw" => {
            lines.shuffle(&mut OsRng);
            lines.truncate(n as usize);
            lines.join("\n")
        }
        _ => return None,
    })
}
fn combo(ui: &mut Ui, label: &str, v: &mut String, choices: &str) {
    let values: Vec<_> = choices
        .split_whitespace()
        .map(|s| (s.to_owned(), s.to_owned()))
        .collect();
    if !values.iter().any(|(s, _)| s == v) {
        *v = values[0].0.clone()
    }
    choose(ui, "mega-format", label, v, &values)
}
fn output_text(ui: &mut Ui, s: &str) {
    if s.is_empty() {
        return;
    }
    Frame::new()
        .fill(FIELD)
        .inner_margin(9)
        .corner_radius(6)
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 2.).max(40.));
            ScrollArea::vertical()
                .id_salt("output-scroll")
                .max_height(if controls::compact(ui) { 96. } else { 210. })
                .show(ui, |ui| {
                    ui.add(Label::new(s).wrap().selectable(true));
                });
        });
}
fn result(ui: &mut Ui, en: bool, s: &str) {
    output_text(ui, s);
    if !s.is_empty() && action_cell(ui, tr(en, "Kopírovat", "Copy"), false) {
        copy_value(ui, ui.id().with("copied"), s.to_owned())
    }
}
fn quick(ui: &mut Ui, id: &str, f: &mut Form, en: bool) {
    let generate = matches!(id, "password" | "uuid" | "draw");
    if !f.started {
        f.started = true;
        f.n = match id {
            "password" => 20.,
            "percent" => 10.,
            _ => 1.,
        };
        f.input = match id {
            "epoch" => chrono::Utc::now().timestamp().to_string(),
            "percent" => "200".into(),
            "color" => "#88CCFF".into(),
            "units" => "1024".into(),
            _ => String::new(),
        };
    }
    let modes = match id {
        "case" => "ABC abc Abc",
        "json" => "Pretty Minify",
        "lines" => "Unique Trim Sort",
        "units" => "MB B KB GB TB",
        "b64" | "urlencode" => "Encode Decode",
        "password" => "ABC123! ABC123",
        _ => "",
    };
    let small = controls::compact(ui);
    let mut edited = false;
    if !modes.is_empty() {
        let options: Vec<_> = modes
            .split_whitespace()
            .map(|key| {
                let label = match key {
                    "Pretty" => tr(en, "Odsadit", "Format"),
                    "Minify" => tr(en, "Zhustit", "Minify"),
                    "Unique" => tr(en, "Bez duplicit", "Unique"),
                    "Trim" => tr(en, "Oříznout", "Trim"),
                    "Sort" => tr(en, "Seřadit", "Sort"),
                    "Encode" => tr(en, "Zakódovat", "Encode"),
                    "Decode" => tr(en, "Dekódovat", "Decode"),
                    "ABC123!" => tr(en, "Se symboly", "With symbols"),
                    "ABC123" => tr(en, "Bez symbolů", "No symbols"),
                    _ => key,
                };
                (key.to_owned(), label.to_owned())
            })
            .collect();
        if f.mode.is_empty() {
            f.mode = options[0].0.clone();
        }
        let before = f.mode.clone();
        choose(ui, id, "", &mut f.mode, &options);
        edited = before != f.mode;
    }
    if !matches!(id, "password" | "uuid") {
        let hint = match id {
            "draw" => tr(
                en,
                "Každou možnost dej na nový řádek",
                "Enter one choice per line",
            ),
            "json" => tr(en, "Vlož JSON…", "Paste JSON…"),
            "color" => "#88CCFF / rgb(136, 204, 255)",
            "percent" => tr(en, "Výchozí hodnota", "Base value"),
            "epoch" => tr(
                en,
                "Unixový čas nebo ISO 8601",
                "Unix timestamp or ISO 8601",
            ),
            "units" => tr(en, "Velikost dat", "Data size"),
            _ => tr(en, "Sem vlož text…", "Paste text here…"),
        };
        let single = matches!(id, "color" | "percent" | "epoch" | "units");
        if !small {
            ui.label(
                RichText::new(if single {
                    hint
                } else {
                    tr(en, "Vstup", "Input")
                })
                .font(controls::font(14., true)),
            );
        }
        let edit = if single {
            TextEdit::singleline(&mut f.input)
        } else {
            TextEdit::multiline(&mut f.input).desired_rows(if small { 3 } else { 6 })
        };
        let edit = edit
            .hint_text(hint)
            .margin(Margin::symmetric(8, 6))
            .desired_width(f32::INFINITY);
        if single {
            edited |= ui.add(edit).changed();
        } else {
            ScrollArea::vertical()
                .id_salt("input-scroll")
                .max_height(if small { 78. } else { 156. })
                .show(ui, |ui| {
                    edited |= ui.add(edit).changed();
                });
        }
    }
    let old_number = f.n;
    if id == "color" {
        let mut c = rgb(&f.input).unwrap_or_default();
        ui.spacing_mut().interact_size = vec2(
            ui.available_width(),
            if controls::compact(ui) { 46. } else { 98. },
        );
        if popup::color_button(ui, "color", &mut c) {
            edited = true;
            f.input = hex(c)
        }
        ui.spacing_mut().interact_size = vec2(40., if controls::compact(ui) { 30. } else { 40. });
    }
    if generate || id == "percent" {
        if id == "percent" {
            let (_, r) = controls::row(
                ui,
                tr(en, "Procenta", "Percentage"),
                "",
                controls::width(ui),
                true,
            );
            controls::place(
                ui,
                r,
                DragValue::new(&mut f.n)
                    .range(-10000.0..=10000.0)
                    .speed(0.1)
                    .suffix(" %"),
            );
        } else {
            let mut n = f.n as i32;
            let pass = id == "password";
            controls::number(
                ui,
                if pass {
                    tr(en, "Délka", "Length")
                } else {
                    tr(en, "Počet", "Count")
                },
                &mut n,
                if pass { 8 } else { 1 },
                if pass { 256 } else { 100 },
            );
            f.n = n as f64;
        }
    }
    if generate || id == "percent" {
        ui.add_space(if controls::compact(ui) { 7. } else { 14. });
    }
    if edited || old_number != f.n {
        f.copied = None;
        if generate {
            f.output.clear();
        }
    }
    let changed = !generate
        || ui
            .add_enabled_ui(id != "draw" || !f.input.trim().is_empty(), |ui| {
                primary(
                    ui,
                    if id == "draw" {
                        tr(en, "Vylosovat", "Draw")
                    } else {
                        tr(en, "Vygenerovat", "Generate")
                    },
                )
            })
            .inner;
    if changed {
        if generate {
            f.copied = None;
        }
        if !generate && f.input.is_empty() && id != "count" {
            f.output.clear();
        } else if let Some(result) = transform(id, &f.input, &f.mode, f.n, en) {
            f.output = result;
        } else {
            f.output.clear();
            ui.colored_label(
                RED,
                match id {
                    "json" => tr(
                        en,
                        "Neplatný JSON. Zkontroluj uvozovky a čárky.",
                        "Invalid JSON. Check quotes and commas.",
                    ),
                    "color" => tr(en, "Zadej HEX nebo RGB.", "Enter HEX or RGB."),
                    "units" | "percent" => {
                        tr(en, "Zkontroluj číselnou hodnotu.", "Check the number.")
                    }
                    _ => tr(en, "Zkontroluj vstup.", "Check the input."),
                },
            );
        }
    }
    if generate && f.output.is_empty() {
        return;
    }
    if !small && !f.output.is_empty() {
        ui.label(RichText::new(tr(en, "Výsledek", "Result")).font(controls::font(14., true)));
    }
    output_text(ui, &f.output);
    let copied = f
        .copied
        .is_some_and(|t| t.elapsed() < Duration::from_secs(1));
    ui.columns(2, |cols| {
        if cols[0]
            .add_enabled_ui(!f.output.is_empty(), |ui| {
                action_cell(
                    ui,
                    if copied {
                        tr(en, "Zkopírováno", "Copied")
                    } else {
                        tr(en, "Kopírovat", "Copy")
                    },
                    !generate,
                )
            })
            .inner
        {
            cols[0].ctx().copy_text(f.output.clone());
            f.copied = Some(Instant::now());
            cols[0].ctx().request_repaint_after(Duration::from_secs(1));
        }
        if cols[1]
            .add_enabled_ui(!f.input.is_empty() || !f.output.is_empty(), |ui| {
                action_cell(ui, tr(en, "Vymazat", "Clear"), false)
            })
            .inner
        {
            f.input.clear();
            f.output.clear();
            f.copied = None;
        }
    });
}
fn clock(ui: &mut Ui, c: &mut Clock, count: bool, en: bool) {
    let small = controls::compact(ui);
    let running = c.since.is_some();
    if c.mins == 0 {
        c.mins = 5
    }
    if count {
        ui.add_enabled_ui(!running, |ui| {
            ui.columns(4, |cols| {
                for (col, m) in cols.iter_mut().zip([1, 5, 10, 25]) {
                    if action_cell(col, &format!("{m} min"), c.mins == m) {
                        c.mins = m;
                        c.elapsed = Duration::ZERO
                    }
                }
            });
            let before = c.mins;
            controls::number(ui, tr(en, "Minuty", "Minutes"), &mut c.mins, 1, 1440);
            if before != c.mins {
                c.elapsed = Duration::ZERO;
            }
        });
    }
    let mut elapsed = c.elapsed + c.since.map(|v| v.elapsed()).unwrap_or_default();
    let total = Duration::from_secs(c.mins * 60);
    if count && elapsed >= total {
        elapsed = total;
        c.since = None;
        c.elapsed = total
    }
    let d = if count {
        total.saturating_sub(elapsed)
    } else {
        elapsed
    };
    let s = format!(
        "{:02}:{:02}:{:02}.{:02}",
        d.as_secs() / 3600,
        d.as_secs() / 60 % 60,
        d.as_secs() % 60,
        d.subsec_millis() / 10
    );
    let w = ui.available_width();
    let height = if small {
        if count {
            101.
        } else {
            if c.laps.is_empty() { 188. } else { 107. }
        }
    } else {
        (ui.available_height() - if count { 80. } else { 100. })
            .clamp(170., if count { 260. } else { 308. })
    };
    let r = ui.allocate_space(vec2(w, height)).1;
    ui.painter().rect(
        r,
        12,
        if small { PANEL } else { BG },
        Stroke::new(1.0_f32, LINE),
        StrokeKind::Inside,
    );
    let progress = if count {
        elapsed.as_secs_f32() / total.as_secs_f32()
    } else {
        elapsed.as_secs_f32() % 60. / 60.
    };
    let c0 = r.center();
    let color = if count && d.is_zero() { green() } else { TEXT };
    let size = (w * 0.132)
        .min(if small { 40. } else { 82. })
        .min(height * 0.4);
    let step = size * 0.59;
    let mut x = c0.x - step * 4.75;
    for ch in s.chars() {
        let dx = if ch.is_ascii_digit() {
            step
        } else {
            step * 0.5
        };
        ui.painter().text(
            pos2(x + dx / 2., c0.y - height * 0.035),
            Align2::CENTER_CENTER,
            ch,
            controls::font(size, true),
            color,
        );
        x += dx;
    }
    let rail = Rect::from_center_size(c0 + vec2(0., height * 0.32), vec2(w * 0.78, 4.));
    ui.painter().rect_filled(rail, 2, LINE);
    ui.painter().rect_filled(
        rail.with_max_x(rail.left() + rail.width() * progress),
        2,
        TEXT,
    );
    if running {
        ui.ctx().request_repaint_after(Duration::from_millis(32));
    }
    ui.columns(if count { 2 } else { 3 }, |cols| {
        let text = if c.since.is_some() {
            tr(en, "Pauza", "Pause")
        } else if !elapsed.is_zero() && !d.is_zero() {
            tr(en, "Pokračovat", "Resume")
        } else {
            "Start"
        };
        if primary(&mut cols[0], text) {
            if c.since.take().is_some() {
                c.elapsed = elapsed
            } else {
                if count && d.is_zero() {
                    c.elapsed = Duration::ZERO
                }
                c.since = Some(Instant::now())
            }
        }
        if !count
            && cols[1]
                .add_enabled_ui(!elapsed.is_zero(), |u| {
                    action_cell(u, tr(en, "Kolo", "Lap"), false)
                })
                .inner
        {
            c.laps.push(s);
        }
        if action_cell(cols.last_mut().unwrap(), "Reset", false) {
            *c = Clock {
                mins: c.mins,
                ..Default::default()
            }
        }
    });
    for (i, lap) in c.laps.iter().enumerate().rev() {
        let r = ui.allocate_space(vec2(w, if small { 30. } else { 40. })).1;
        ui.painter().rect_filled(r, 7, FIELD);
        ui.painter().text(
            r.left_center() + vec2(12., 0.),
            Align2::LEFT_CENTER,
            format!("{}  {:02}", tr(en, "Kolo", "Lap"), i + 1),
            controls::font(13., true),
            MUTED,
        );
        ui.painter().text(
            r.right_center() - vec2(12., 0.),
            Align2::RIGHT_CENTER,
            lap,
            controls::font(14., true),
            TEXT,
        );
    }
}
fn copy_feedback(ui: &mut Ui, en: bool) {
    let key = ui.id().with("copied");
    if let Some((text, when)) = ui.data(|d| d.get_temp::<(String, Instant)>(key)) {
        let wait = Duration::from_millis(1250).saturating_sub(when.elapsed());
        if !wait.is_zero() {
            ui.ctx().request_repaint_after(wait);
            ui.colored_label(
                green(),
                format!("{}  ·  {}", tr(en, "Zkopírováno", "Copied"), text),
            );
        }
    }
}
fn copy_value(ui: &Ui, key: Id, text: String) {
    ui.ctx().copy_text(text.clone());
    ui.data_mut(|d| d.insert_temp(key, (text, Instant::now())));
    ui.ctx().request_repaint();
}
fn studio(ui: &mut Ui, id: &str, f: &mut Form, en: bool) {
    let copy_id = ui.id().with("copied");
    let c = f.col.get_or_insert([[133, 188, 255], [12, 12, 16]]);
    let small = controls::compact(ui);
    ui.columns(if id == "shades" { 1 } else { 2 }, |cols| {
        for (i, col) in cols.iter_mut().enumerate() {
            col.label(
                RichText::new(match (id, i) {
                    ("contrast", 0) => "Text",
                    ("contrast", _) => tr(en, "Pozadí", "Background"),
                    ("shades", _) => tr(en, "Základní barva", "Base colour"),
                    (_, 0) => tr(en, "Začátek", "Start colour"),
                    _ => tr(en, "Konec", "End colour"),
                })
                .color(MUTED),
            );
            col.horizontal(|ui| {
                ui.spacing_mut().interact_size =
                    vec2(if small { 36. } else { 56. }, if small { 34. } else { 46. });
                popup::color_button(ui, (id, i), &mut c[i]);
                if action_cell(ui, &hex(c[i]), false) {
                    copy_value(ui, copy_id, hex(c[i]))
                }
            });
        }
    });
    if id == "contrast" {
        let x = lum(c[0]);
        let y = lum(c[1]);
        let ratio = (x.max(y) + 0.05) / (x.min(y) + 0.05);
        let r = ui
            .allocate_space(vec2(ui.available_width(), if small { 134. } else { 270. }))
            .1;
        ui.painter().rect(
            r,
            10,
            paint(c[1]),
            Stroke::new(1.0_f32, LINE),
            StrokeKind::Inside,
        );
        ui.painter().text(
            r.center() - vec2(0., 19.),
            Align2::CENTER_CENTER,
            "Aa",
            controls::font(if small { 58. } else { 94. }, true),
            paint(c[0]),
        );
        let grade = if ratio >= 7. {
            "AAA"
        } else if ratio >= 4.5 {
            "AA"
        } else if ratio >= 3. {
            tr(en, "AA · velký text", "AA · large text")
        } else {
            tr(en, "Nízký kontrast", "Low contrast")
        };
        ui.painter().text(
            r.center() + vec2(0., if small { 42. } else { 73. }),
            Align2::CENTER_CENTER,
            format!("{ratio:.2} : 1   ·   {grade}"),
            controls::font(if small { 15. } else { 20. }, true),
            if lum(c[1]) > 0.18 { BG } else { TEXT },
        );
    } else if id == "shades" {
        ui.horizontal_wrapped(|ui| {
            for i in -5..=5 {
                let color = c[0].map(|x| {
                    (x as f32 + (if i < 0 { 0. } else { 255. } - x as f32) * (i as f32).abs() / 6.)
                        as u8
                });
                if ui
                    .add(
                        Button::new(RichText::new(hex(color)).color(if lum(color) > 0.18 {
                            BG
                        } else {
                            TEXT
                        }))
                        .fill(paint(color)),
                    )
                    .clicked()
                {
                    copy_value(ui, copy_id, hex(color))
                }
            }
        });
    } else {
        controls::number(ui, tr(en, "Úhel (°)", "Angle (°)"), &mut f.angle, 0, 360);
        let r = ui
            .allocate_space(vec2(ui.available_width(), if small { 58. } else { 164. }))
            .1;
        let dir = Vec2::angled((f.angle as f32 - 90.).to_radians());
        let scale = dir.abs().dot(r.size());
        let mut mesh = Mesh::default();
        for p in [
            r.left_top(),
            r.right_top(),
            r.left_bottom(),
            r.right_bottom(),
        ] {
            mesh.colored_vertex(
                p,
                paint(c[0]).lerp_to_gamma(paint(c[1]), 0.5 + (p - r.center()).dot(dir) / scale),
            );
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        ui.painter().add(mesh);
        result(
            ui,
            en,
            &format!(
                "linear-gradient({}deg, {}, {})",
                f.angle,
                hex(c[0]),
                hex(c[1])
            ),
        );
    }
    copy_feedback(ui, en);
}
#[derive(Default)]
struct FramePreview {
    length: Option<f64>,
    at: Option<u64>,
    updated: Option<Instant>,
    pending: Option<mpsc::Receiver<(u64, Option<f64>, Option<ColorImage>)>>,
    texture: Option<TextureHandle>,
}
fn preview_frame(path: &Path, t: u64) -> Option<ColorImage> {
    let out = engine::hidden(std::process::Command::new(engine::tool("ffmpeg.exe")))
        .args([
            "-nostdin",
            "-protocol_whitelist",
            "file,pipe",
            "-v",
            "error",
            "-ss",
            &format!("{:.2}", t as f64 / 100.),
            "-i",
        ])
        .arg(path)
        .args([
            "-map",
            "0:V:0",
            "-frames:v",
            "1",
            "-vf",
            "scale=640:360:force_original_aspect_ratio=decrease",
            "-f",
            "image2pipe",
            "-c:v",
            "png",
            "pipe:1",
        ])
        .output()
        .ok()?;
    let img = image::load_from_memory(&out.stdout).ok()?.into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        &img,
    ))
}
fn frame_ui(ui: &mut Ui, preview: &mut FramePreview, path: &Path, option: &mut String, en: bool) {
    if let Some(rx) = &preview.pending
        && let Ok((at, len, img)) = rx.try_recv()
    {
        preview.pending = None;
        preview.length = len;
        if preview.at == Some(at) {
            preview.texture = img.map(|v| ui.ctx().load_texture("frame", v, Default::default()));
        }
    }
    let small = controls::compact(ui);
    let r = ui
        .allocate_space(vec2(
            ui.available_width(),
            if small {
                109.
            } else {
                (ui.available_height() - 170.).clamp(135., 360.)
            },
        ))
        .1;
    let mut time = option.parse::<f64>().unwrap_or_default();
    let max = preview
        .length
        .map_or(86400., |n| (n - 0.05).clamp(0., 86400.));
    time = time.clamp(0., max);
    let row = ui
        .allocate_space(vec2(ui.available_width(), if small { 30. } else { 40. }))
        .1;
    let num = row.with_min_x(row.right() - if small { 86. } else { 109. });
    controls::place(
        ui,
        num,
        DragValue::new(&mut time)
            .range(0.0..=max)
            .speed(0.01)
            .fixed_decimals(2)
            .suffix(" s"),
    );
    let rail = row.with_max_x(num.left() - 12.).shrink2(vec2(6., 0.));
    let resp = ui
        .interact(rail, ui.id().with("time"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    if preview.length.is_some()
        && let Some(p) = resp.interact_pointer_pos()
    {
        time = max * ((p.x - rail.left()) / rail.width()).clamp(0., 1.) as f64
    }
    let at = (time * 100.).round() as u64;
    *option = format!("{:.2}", at as f64 / 100.);
    let line = Rect::from_center_size(rail.center(), vec2(rail.width(), 4.));
    let x = line.left() + line.width() * (time / max.max(0.01)) as f32;
    ui.painter().rect_filled(line, 2, LINE);
    ui.painter().rect_filled(line.with_max_x(x), 2, TEXT);
    ui.painter()
        .circle_filled(pos2(x, line.center().y), 5.5, TEXT);
    if preview.at != Some(at) {
        preview.at = Some(at);
        preview.updated = Some(Instant::now());
        preview.texture = None;
    }
    if let Some(changed) = preview.updated
        && preview.pending.is_none()
    {
        let wait = Duration::from_millis(170).saturating_sub(changed.elapsed());
        if !wait.is_zero() {
            ui.ctx().request_repaint_after(wait)
        } else {
            let (tx, rx) = mpsc::channel();
            preview.pending = Some(rx);
            preview.updated = None;
            let file = path.to_owned();
            let ctx = ui.ctx().clone();
            let length = preview.length;
            std::thread::spawn(move || {
                let len = length.or_else(|| {
                    let out =
                        engine::hidden(std::process::Command::new(engine::tool("ffprobe.exe")))
                            .args([
                                "-v",
                                "error",
                                "-protocol_whitelist",
                                "file,pipe",
                                "-show_entries",
                                "format=duration",
                                "-of",
                                "csv=p=0",
                            ])
                            .arg(&file)
                            .output()
                            .ok()?;
                    String::from_utf8_lossy(&out.stdout)
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite() && *v > 0.)
                });
                let _ = tx.send((at, len, preview_frame(&file, at)));
                ctx.request_repaint();
            });
        }
    }
    ui.painter().rect_filled(r, 9, Color32::BLACK);
    if let Some(tex) = &preview.texture {
        let d = tex.size_vec2();
        let sz = d * (r.width() / d.x).min(r.height() / d.y);
        ui.painter().image(
            tex.id(),
            Rect::from_center_size(r.center(), sz),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else if preview.updated.is_some() || preview.pending.is_some() {
        controls::place(
            ui,
            Rect::from_center_size(r.center(), Vec2::splat(18.)),
            Spinner::new(),
        );
    } else {
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            tr(en, "Náhled není dostupný", "Preview unavailable"),
            controls::font(13., false),
            MUTED,
        );
    }
}
fn photo(ctx: &Context, p: &Path) -> Result<Photo> {
    let mut data = engine::finder_pixels(p)?;
    let dims = data.split_off(data.len() - 8);
    let (w, h) = (
        u32::from_le_bytes(dims[..4].try_into().unwrap()),
        u32::from_le_bytes(dims[4..].try_into().unwrap()),
    );
    let pixels = image::RgbaImage::from_raw(w, h, data).ok_or("Pixels")?;
    let preview = image::imageops::thumbnail(
        &pixels,
        1200.min(w)
            .min((900u64 * w as u64 / h as u64).max(1) as u32),
        900.min(h)
            .min((1200u64 * h as u64 / w as u64).max(1) as u32),
    );
    let texture = ctx.load_texture(
        "image",
        ColorImage::from_rgba_unmultiplied([preview.width() as _, preview.height() as _], &preview),
        Default::default(),
    );
    let mut hist = HashMap::<[u8; 3], (usize, [u8; 3])>::new();
    for p in preview.pixels().filter(|p| p[3] > 15) {
        let col = [p[0], p[1], p[2]];
        hist.entry(col.map(|v| v / 32)).or_insert((0, col)).0 += 1;
    }
    let mut colors: Vec<_> = hist.into_values().collect();
    colors.sort_by_key(|v| std::cmp::Reverse(v.0));
    Ok(Photo {
        texture,
        pixels,
        colors: colors.iter().take(12).map(|v| v.1).collect(),
        xy: (w / 2, h / 2),
        lens: Default::default(),
    })
}
#[derive(Default)]
struct Lens {
    center: Vec2,
    scale: f32,
    tile: Option<([u32; 4], TextureHandle)>,
}
impl Form {
    pub fn inspecting(&self) -> bool {
        self.photo.is_some()
    }
}
fn inspect(ui: &mut Ui, ph: &mut Photo, en: bool) {
    let small = controls::compact(ui);
    let (w, h) = ph.pixels.dimensions();
    let dims = vec2(w as f32, h as f32);
    let row_h = if small { 28. } else { 36. };
    let spare = if small { 49. } else { 68. };
    let height = (ui.available_height()
        - row_h
        - spare
        - ui.spacing().item_spacing.y * 2.
        - if small { 2. } else { 18. })
    .max(95.);
    let (area, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    let row = ui.allocate_space(vec2(ui.available_width(), row_h)).1;
    let r = area.shrink(2.);
    let zoom = &mut ph.lens;
    let fit = (r.width() / dims.x).min(r.height() / dims.y);
    let cover = (r.width() / dims.x).max(r.height() / dims.y);
    let max = fit.max(48.);
    if zoom.scale == 0. {
        zoom.scale = cover.min(fit * 3.).min(max);
        zoom.center = dims / 2.;
    }
    let old_xy = ph.xy;
    let width = if small { 66. } else { 86. };
    let x = row.with_max_x(row.left() + width);
    controls::place(
        ui,
        x,
        DragValue::new(&mut ph.xy.0).range(0..=w - 1).prefix("X "),
    );
    controls::place(
        ui,
        x.translate(vec2(width + 5., 0.)),
        DragValue::new(&mut ph.xy.1).range(0..=h - 1).prefix("Y "),
    );
    if !ui.ctx().wants_keyboard_input() {
        let delta = ui.input(|i| {
            vec2(
                i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32,
                i.num_presses(Key::ArrowDown) as f32 - i.num_presses(Key::ArrowUp) as f32,
            )
        });
        ph.xy = (
            ((ph.xy.0 as f32 + delta.x) as u32).min(w - 1),
            ((ph.xy.1 as f32 + delta.y) as u32).min(h - 1),
        );
    }
    let plus = row.with_min_x(row.right() - row_h - 3.);
    let mid = plus
        .translate(vec2(-plus.width() - 4., 0.))
        .with_min_x(plus.left() - if small { 70. } else { 90. });
    let minus = plus.translate(vec2(mid.left() - 4. - plus.right(), 0.));
    let inc = controls::choice(ui, plus, "+", false).clicked();
    let dec = controls::choice(ui, minus, "−", false).clicked();
    let reset = controls::choice(ui, mid, &format!("{:.0}%", zoom.scale * 100.), false)
        .on_hover_text(tr(en, "Celý obrázek", "Fit image"))
        .clicked();
    if minus.left() - x.right() - width > 148. {
        ui.painter().text(
            pos2((x.right() + width + 5. + minus.left()) / 2., row.center().y),
            Align2::CENTER_CENTER,
            format!("{w} × {h} px"),
            controls::font(12., false),
            MUTED,
        );
    }
    let pointer = response.hover_pos().unwrap_or(r.center());
    let scroll = if response.hovered() {
        ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y))
    } else {
        0.
    };
    let prev = zoom.scale;
    zoom.scale = (prev
        * (scroll * 0.006).exp()
        * if inc {
            2.
        } else if dec {
            0.5
        } else {
            1.
        })
    .clamp(fit, max);
    let selected = vec2(ph.xy.0 as f32 + 0.5, ph.xy.1 as f32 + 0.5);
    if inc || dec {
        zoom.center = selected
    } else if scroll != 0. {
        zoom.center += (pointer - r.center()) * (1. / prev - 1. / zoom.scale);
    }
    if reset || response.double_clicked() {
        zoom.scale = fit;
        zoom.center = dims / 2.;
    }
    if response.dragged() {
        zoom.center -= response.drag_delta() / zoom.scale;
    }
    let half = r.size() / (2. * zoom.scale);
    if ph.xy != old_xy {
        let safe = (half - Vec2::splat(1.)).max(Vec2::ZERO);
        zoom.center = zoom.center.clamp(selected - safe, selected + safe);
    }
    let lo = half.min(dims / 2.);
    zoom.center = zoom.center.clamp(lo, dims - lo);
    let origin = r.center() - zoom.center * zoom.scale;
    let visible = Rect::from_min_size(origin, dims * zoom.scale).intersect(r);
    let transform = |p: Pos2| (p - origin) / zoom.scale;
    if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
        && visible.contains(p)
    {
        let px = transform(p);
        ph.xy = ((px.x as u32).min(w - 1), (px.y as u32).min(h - 1));
    }
    response.on_hover_cursor(if ui.input(|i| i.pointer.primary_down()) {
        CursorIcon::Grabbing
    } else {
        CursorIcon::Crosshair
    });
    ui.painter().rect(
        area,
        8,
        FIELD,
        Stroke::new(1.0_f32, LINE),
        StrokeKind::Inside,
    );
    let from = transform(visible.min).floor().max(Vec2::ZERO);
    let to = transform(visible.max).ceil().min(dims);
    let p = ui
        .painter()
        .with_clip_rect(visible.intersect(ui.clip_rect()));
    // Upload just the visible source pixels when inspecting a large original.
    if (to - from).max_elem() <= 2048. && zoom.scale >= 1. {
        let key = [
            from.x as u32,
            from.y as u32,
            (to.x - from.x) as u32,
            (to.y - from.y) as u32,
        ];
        if zoom.tile.as_ref().is_none_or(|(k, _)| *k != key) {
            let [x, y, tw, th] = key;
            let crop = image::imageops::crop_imm(&ph.pixels, x, y, tw, th).to_image();
            let tex = ui.ctx().load_texture(
                "pixels",
                ColorImage::from_rgba_unmultiplied([tw as _, th as _], &crop),
                TextureOptions::NEAREST,
            );
            zoom.tile = Some((key, tex));
        }
        let tex = &zoom.tile.as_ref().unwrap().1;
        p.image(
            tex.id(),
            Rect::from_min_max(origin + from * zoom.scale, origin + to * zoom.scale),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        zoom.tile = None;
        p.image(
            ph.texture.id(),
            Rect::from_min_size(origin, dims * zoom.scale),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    }
    if zoom.scale >= 12. {
        let stroke = Stroke::new(1.0_f32, Color32::from_black_alpha(65));
        for x in from.x as u32..=to.x as u32 {
            p.vline(origin.x + x as f32 * zoom.scale, visible.y_range(), stroke);
        }
        for y in from.y as u32..=to.y as u32 {
            p.hline(visible.x_range(), origin.y + y as f32 * zoom.scale, stroke);
        }
    }
    let center = origin + vec2(ph.xy.0 as f32 + 0.5, ph.xy.1 as f32 + 0.5) * zoom.scale;
    for (radius, col) in [(6., Color32::BLACK), (4.5, Color32::WHITE)] {
        p.circle_stroke(center, radius, Stroke::new(1.5_f32, col));
    }
}
fn show_photo(ui: &mut Ui, id: &str, ph: &mut Photo, en: bool) {
    let small = controls::compact(ui);
    let d = ph.texture.size_vec2();
    let (w, h) = ph.pixels.dimensions();
    let finder = id == "finder";
    if !finder {
        let height = if small {
            126.
        } else {
            (ui.available_height() - 132.).clamp(156., 540.)
        };
        let area = ui.allocate_space(vec2(ui.available_width(), height)).1;
        ui.painter()
            .rect(area, 9, BG, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        let size = d * ((area.width() - 6.) / d.x).min((height - 6.) / d.y);
        let r = Rect::from_center_size(area.center(), size);
        ui.painter().image(
            ph.texture.id(),
            r,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        inspect(ui, ph, en);
        let [red, g, b, a] = ph.pixels.get_pixel(ph.xy.0, ph.xy.1).0;
        let col = [red, g, b];
        let r = ui
            .allocate_space(vec2(ui.available_width(), if small { 49. } else { 68. }))
            .1;
        ui.painter()
            .rect(r, 9, FIELD, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        let chip = r.shrink(7.);
        ui.painter().rect(
            chip.with_max_x(chip.left() + chip.height()),
            6,
            paint(col),
            Stroke::new(1.0_f32, MUTED),
            StrokeKind::Inside,
        );
        let p = r.left_center() + vec2(r.height() + 5., 0.);
        let hexcode = hex(col);
        let rgb = format!("rgb({red}, {g}, {b})");
        ui.painter().text(
            p - vec2(0., 9.),
            Align2::LEFT_CENTER,
            &hexcode,
            controls::font(if small { 14. } else { 17. }, true),
            TEXT,
        );
        let details = format!("{rgb}  ·  {}%", (a as f32 / 2.55).round());
        ui.painter().text(
            p + vec2(0., 10.),
            Align2::LEFT_CENTER,
            details,
            controls::font(12., false),
            MUTED,
        );
        let button = r
            .shrink(8.)
            .with_min_x(r.right() - if small { 76. } else { 106. });
        let key = ui.id().with("copy-hex");
        let done = ui
            .data(|d| d.get_temp::<Instant>(key))
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1));
        if controls::choice(ui, button, if done { "OK" } else { "HEX" }, true).clicked() {
            ui.ctx().copy_text(hexcode);
            ui.data_mut(|d| d.insert_temp(key, Instant::now()));
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        let copy = ui
            .interact(
                r.with_max_x(button.left() - 4.),
                ui.id().with("rgb"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        controls::tooltip(&copy, tr(en, "Kopírovat RGB", "Copy RGB"));
        if copy.clicked() {
            ui.ctx().copy_text(rgb)
        }
        return;
    }
    ui.label(format!(
        "{w} × {h} px · {:.2} MP",
        w as f32 * h as f32 / 1e6
    ));
    if id == "palette" {
        let copy_id = ui.id().with("copied");
        ui.horizontal_wrapped(|ui| {
            for c in &ph.colors {
                if ui
                    .add(
                        Button::new(RichText::new(hex(*c)).color(if lum(*c) > 0.18 {
                            BG
                        } else {
                            TEXT
                        }))
                        .fill(paint(*c)),
                    )
                    .clicked()
                {
                    copy_value(ui, copy_id, hex(*c))
                }
            }
        });
        copy_feedback(ui, en);
    } else {
        let text = format!("{w} × {h} px · {:.3} : 1", w as f64 / h as f64);
        if action_cell(
            ui,
            tr(
                en,
                "Kopírovat rozměry a poměr",
                "Copy size and aspect ratio",
            ),
            true,
        ) {
            copy_value(ui, ui.id().with("copied"), text);
        }
        copy_feedback(ui, en);
    }
}
impl App {
    pub fn work(
        &mut self,
        job: impl FnOnce(&AtomicBool) -> (Vec<PathBuf>, String) + Send + 'static,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.cancel.store(false, SeqCst);
        self.paths.clear();
        self.notice.clear();
        let cancel = self.cancel.clone();
        let a = self.a.clone();
        std::thread::spawn(move || {
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&cancel)))
                .unwrap_or_else(|_| (vec![], String::from("Error")));
            let _ = a.emit("result", out);
        });
    }
    pub fn tool_ui(&mut self, ui: &mut Ui) {
        let en = self.p.en;
        let t = self.items[self.selected].clone();
        let id = t["id"].as_str().unwrap();
        let ty = t["type"].as_str().unwrap();
        match ty {
            "pocket" => return self.pocket_ui(ui),
            "island" => return self.suite.island(ui, en, &mut self.p.suite),
            "pulse" => return self.suite.pulse(ui, en, &mut self.p.suite),
            _ => {}
        }
        if ty == "clicker" {
            self.clicker(ui);
            return;
        }
        if matches!(ty, "disk" | "uninstall") {
            self.storage.ui(ui, en, ty, self.a.hwnd != 0);
            return;
        }
        if ty == "sorter" {
            self.sorter_ui(ui);
            return;
        }
        if ty == "share" {
            self.share_ui(ui);
            return;
        }
        if ty == "voice" {
            self.voice.ui(ui, en, self.a.hwnd != 0);
            return;
        }
        if ty == "narration" {
            let folder = self.p.folder.clone();
            self.narration
                .ui(ui, en, &mut self.p.narration, &folder, self.a.hwnd != 0);
            return;
        }
        if matches!(
            ty,
            "wifimic"
                | "wificam"
                | "touchpad"
                | "clipboard"
                | "second"
                | "speaker"
                | "portal"
                | "deck"
        ) {
            self.connect.ui(
                ui,
                en,
                ty,
                &mut self.voice,
                self.a.hwnd != 0,
                &mut self.p.mobile,
                &self.a,
                &self.p.suite,
                &mut self.suite.portal,
                &self.p.folder,
            );
            if ty == "portal" {
                self.suite.portal.portal_ui(ui, en, &mut self.p.suite.edge);
            }
            if ty == "deck" && !self.connect.active() {
                self.suite.editor.edit(ui, en, &mut self.p.suite.deck);
            }
            return;
        }
        if ty == "ocr" || ty == "translate" {
            self.vision.ui(ui, en, &self.p.folder, ty == "translate");
            return;
        }
        if ty == "screenshot" {
            self.shot_ui(ui);
            return;
        }
        if ty == "phone" {
            self.phone_ui(ui);
            return;
        }
        if ty == "mixer" || ty == "microphone" {
            self.audio_ui(ui, ty == "microphone");
            return;
        }
        if ty == "display" {
            self.display_ui(ui);
            return;
        }
        let small = controls::compact(ui);
        let short = ui.ctx().screen_rect().height() < 440.;
        ui.spacing_mut().interact_size.y = if small { 30. } else { 40. };
        if !small && !short && !(id == "finder" && self.tool.inspecting()) {
            ui.spacing_mut().item_spacing.y = 11.;
            let head = ui.allocate_space(vec2(ui.available_width(), 32.)).1;
            ui.painter().rect_filled(
                Rect::from_center_size(head.left_center() + vec2(16., 0.), Vec2::splat(32.)),
                8,
                Color32::from_rgb(23, 47, 38),
            );
            self.icon(
                ui.painter(),
                id,
                head.left_center() + vec2(16., 0.),
                19.,
                green(),
            );
            let line = controls::single_line(
                ui,
                t["sub"].as_str().unwrap_or(""),
                controls::font(15., true),
                MUTED,
                head.width() - 47.,
            );
            ui.painter().galley(
                head.left_center() + vec2(44., -line.size().y / 2.),
                line,
                MUTED,
            );
        }
        let upload = self.icons.get("upload").map(|tex| tex.id());
        let f = &mut self.tool;
        if ty == "limiter" {
            return self.limiter.ui(ui, en, &mut self.p.limit);
        }
        if ty == "netcheck" { return self.netcheck.ui(ui, en, primary); }
        if ty == "restore" { return self.restore_ui(ui); }
        if ty == "duplicate" { return self.duplicate_ui(ui); }
        if ty == "quick" {
            if id == "countdown" || id == "watch" {
                let n = usize::from(id == "countdown");
                clock(ui, &mut self.clocks[n], n == 1, en)
            } else {
                quick(ui, id, f, en)
            }
            return;
        }
        if ty == "studio" {
            studio(ui, id, f, en);
            return;
        }
        let multi = matches!(id, "mega" | "paper");
        let file = ty == "file" || ty == "finder";
        if file {
            let mut files = ui.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|x| x.path.clone())
                    .collect::<Vec<_>>()
            });
            let small = controls::compact(ui);
            let pick;
            if let Some(first) = f.files.first() {
                let r = ui
                    .allocate_space(vec2(ui.available_width(), if small { 31. } else { 42. }))
                    .1;
                let clear = r.with_min_x(r.right() - r.height());
                let change = clear
                    .translate(vec2(-r.height() - 6., 0.))
                    .with_min_x(clear.left() - if small { 87. } else { 112. });
                let title_rect = if small && id == "finder" {
                    let expand = change
                        .translate(vec2(-change.width() - 6., 0.))
                        .with_min_x(change.left() - if en { 84. } else { 105. });
                    if controls::choice(ui, expand, tr(en, "Velké okno", "Expand"), false).clicked()
                    {
                        let _ = self.a.emit("mode", ());
                    }
                    let drag = r.with_max_x(expand.left() - 6.);
                    if ui
                        .interact(drag, ui.id().with("drag-photo"), Sense::drag())
                        .drag_started()
                    {
                        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag)
                    }
                    drag
                } else {
                    r.with_max_x(change.left() - 6.)
                };
                let title = if multi {
                    format!(
                        "{}  ·  {}",
                        f.files.len(),
                        first.file_name().unwrap_or_default().to_string_lossy()
                    )
                } else {
                    first
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                };
                let g = controls::single_line(
                    ui,
                    &title,
                    controls::font(if small { 13. } else { 15. }, true),
                    TEXT,
                    title_rect.width() - 2.,
                );
                if g.elided {
                    let resp =
                        ui.interact(title_rect, ui.id().with("selected-path"), Sense::hover());
                    controls::tooltip(&resp, &first.to_string_lossy());
                }
                ui.painter()
                    .galley(r.left_center() - vec2(0., g.size().y / 2.), g, TEXT);
                pick = controls::choice(ui, change, tr(en, "Vyměnit", "Replace"), false).clicked();
                if controls::place(ui, clear, Button::new("×"))
                    .on_hover_text(tr(en, "Odebrat", "Remove"))
                    .clicked()
                {
                    f.files.clear();
                    f.frame = Default::default();
                    f.photo = None;
                    self.paths.clear();
                    self.notice.clear();
                }
            } else {
                let tall =
                    ty == "finder" || (!multi && t["options"].is_null() && t["number"].is_null());
                let height = if small || short {
                    if ty == "finder" {
                        230.
                    } else if tall {
                        127.
                    } else {
                        if multi { 60. } else { 74. }
                    }
                } else {
                    if ty == "finder" {
                        (ui.available_height() - 32.).clamp(210., 482.)
                    } else if tall {
                        240.
                    } else {
                        166.
                    }
                };
                let (zone, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
                let glow = ui.ctx().animate_bool(
                    resp.id.with("over"),
                    resp.hovered() || ui.input(|i| !i.raw.hovered_files.is_empty()),
                );
                ui.painter().rect(
                    zone,
                    11,
                    FIELD.lerp_to_gamma(LINE, glow),
                    Stroke::new(
                        1.0_f32,
                        Color32::from_rgb(62, 63, 72).lerp_to_gamma(green(), glow),
                    ),
                    StrokeKind::Inside,
                );
                let center = height > 99.;
                let icon = if center {
                    zone.center() - vec2(0., if small { 26. } else { 33. })
                } else {
                    zone.left_center() + vec2(25., 0.)
                };
                if let Some(tex) = upload {
                    ui.painter().image(
                        tex,
                        Rect::from_center_size(
                            icon,
                            Vec2::splat(if !center {
                                19.
                            } else if small {
                                24.
                            } else {
                                31.
                            }),
                        ),
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        TEXT,
                    );
                }
                let desc = t["formats"].as_str().unwrap_or(if multi {
                    tr(
                        en,
                        "Video, zvuk, obrázky, titulky",
                        "Video, audio, images, subtitles",
                    )
                } else {
                    "PNG, JPG, WebP, BMP, GIF"
                });
                let start = if center {
                    zone.center() + vec2(0., 9.)
                } else {
                    zone.left_center() + vec2(46., -10.)
                };
                for (i, title) in [
                    if ty == "finder" {
                        tr(
                            en,
                            "Vybrat nebo přetáhnout obrázek",
                            "Select or drop an image",
                        )
                    } else if multi {
                        tr(en, "Vybrat nebo přetáhnout soubory", "Select or drop files")
                    } else {
                        tr(en, "Vybrat nebo přetáhnout soubor", "Select or drop a file")
                    },
                    desc,
                ]
                .iter()
                .enumerate()
                {
                    let col = if i == 0 { TEXT } else { MUTED };
                    let g = controls::single_line(
                        ui,
                        title,
                        controls::font(
                            if i == 0 {
                                if small { 13. } else { 17. }
                            } else if small {
                                12.
                            } else {
                                14.
                            },
                            i == 0,
                        ),
                        col,
                        zone.width() - if center { 20. } else { 54. },
                    );
                    let at = start
                        + vec2(
                            if center { -g.size().x / 2. } else { 0. },
                            i as f32 * if small { 21. } else { 25. } - g.size().y / 2.,
                        );
                    ui.painter().galley(at, g, col);
                }
                pick = resp.on_hover_cursor(CursorIcon::PointingHand).clicked();
            }
            if pick {
                let dialog = rfd::FileDialog::new();
                files = if multi {
                    dialog.pick_files().unwrap_or_default()
                } else {
                    dialog.pick_file().into_iter().collect()
                };
            }
            if !files.is_empty() {
                if !multi {
                    files.truncate(1)
                }
                if ty == "finder" {
                    match photo(ui.ctx(), &files[0]) {
                        Ok(ph) => f.photo = Some(ph),
                        Err(e) => {
                            self.notice = e;
                            return;
                        }
                    }
                }
                f.files = files;
                f.frame = Default::default();
                self.paths.clear();
                self.notice.clear();
                ui.ctx().request_repaint();
                return;
            }
            if ty == "finder" {
                if let Some(ph) = &mut f.photo {
                    show_photo(ui, id, ph, en)
                }
                return;
            }
        } else {
            let empty = f.input.trim().is_empty();
            let r = ui
                .allocate_space(vec2(ui.available_width(), if small { 34. } else { 46. }))
                .1;
            let b = r.with_min_x(r.right() - if small { 70. } else { 98. });
            let field = r.with_max_x(b.left() - 8.);
            let hint = if ty == "text" {
                tr(en, "Text nebo odkaz", "Text or URL")
            } else {
                t["placeholder"].as_str().unwrap_or_else(|| tr(en, "Vlož odkaz na video…", "Paste a video link…"))
            };
            let response = controls::place(
                ui,
                field,
                TextEdit::singleline(&mut f.input)
                    .hint_text(hint)
                    .margin(Margin::symmetric(10, if small { 7 } else { 12 }))
                    .desired_width(field.width() - 20.),
            );
            if response.changed() {
                self.paths.clear();
                self.notice.clear();
            }
            if controls::choice(
                ui,
                b,
                if empty {
                    tr(en, "Vložit", "Paste")
                } else {
                    tr(en, "Smazat", "Clear")
                },
                false,
            )
            .clicked()
            {
                f.input.clear();
                self.paths.clear();
                self.notice.clear();
                response.request_focus();
                if empty {
                    ui.ctx().send_viewport_cmd(ViewportCommand::RequestPaste);
                }
            }
        }
        let invalid = ty == "url"
            && !f.input.trim().is_empty()
            && engine::media_url(&engine::Job {
                kind: id.into(),
                option: String::new(),
                source: f.input.clone(),
            })
            .is_err();
        let option = self
            .p
            .options
            .entry(id.into())
            .or_insert_with(|| t["opt"].as_str().unwrap_or("").to_string());
        let label = t["label"].as_str().unwrap_or("");
        if id == "tiktokvideo" && option.is_empty() {
            *option = "auto".into();
        }
        let original_option = option.clone();
        let original_quality = f.quality.clone();
        if id == "paper" {
            let ext = f.files.first().and_then(|p| p.extension()).unwrap_or_default().to_string_lossy().to_ascii_lowercase();
            let options: Vec<(String, String)> = if matches!(ext.as_str(), "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp") {
                vec![("to-pdf".into(), tr(en, "Office → PDF", "Word/Excel → PDF").into())]
            } else if ext == "pdf" {
                vec![
                    ("pdf-png".into(), tr(en, "PDF stránky → PNG", "PDF pages → PNG").into()),
                    ("compress-pdf".into(), tr(en, "Zmenšit PDF", "Compress PDF").into()),
                    ("ocr-pdf".into(), tr(en, "OCR → hledatelný text", "OCR → searchable text").into()),
                ]
            } else {
                vec![("to-pdf".into(), tr(en, "Obrázek → PDF", "Image → PDF").into())]
            };
            if !options.iter().any(|(key, _)| key == option) {
                *option = options[0].0.clone();
            }
            choose(ui, "paper-format", tr(en, "Akce", "Action"), option, &options);
        } else if multi {
            let ext = f
                .files
                .first()
                .and_then(|p| p.extension())
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            let has = |s: &str| s.split_whitespace().any(|x| x == ext);
            let fmts = if has(
                "png jpg jpeg webp bmp tiff tif ico avif tga ppm pgm pbm jfif jpe apng",
            ) {
                "png jpg webp bmp tiff ico avif tga ppm pdf"
            } else if has(
                "mp3 wav flac m4a aac opus ogg aiff aif wma ac3 caf mp2 oga amr ape alac mka",
            ) {
                "mp3 wav flac m4a aac opus ogg aiff wma ac3 caf"
            } else if has("srt vtt ass ssa") {
                "srt vtt ass"
            } else {
                "mp4 mkv mov webm avi m4v ts flv ogv gif mp3 wav flac m4a aac opus ogg aiff wma ac3 caf png jpg webp bmp tiff ico avif tga ppm pdf srt vtt ass"
            };
            combo(ui, tr(en, "Formát", "Format"), option, fmts);
            if f.quality.is_empty() {
                f.quality = "normal".into()
            }
            choose(
                ui,
                "quality",
                tr(en, "Kvalita", "Quality"),
                &mut f.quality,
                &[
                    ("normal".into(), tr(en, "Běžná", "Normal").into()),
                    ("small".into(), tr(en, "Malý soubor", "Small file").into()),
                    ("high".into(), tr(en, "Vysoká", "High").into()),
                ],
            );
        } else if let Some(opts) = t["options"].as_object() {
            let mut list = opts
                .iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
                .collect::<Vec<_>>();
            if list.iter().all(|(k, _)| k.parse::<u32>().is_ok()) {
                list.sort_by_key(|(k, _)| k.parse::<u32>().unwrap())
            }
            choose(ui, id, label, option, &list)
        } else if t["number"].is_array() {
            if id == "frame" {
                if let Some(path) = f.files.first() {
                    frame_ui(ui, &mut f.frame, path, option, en)
                } else {
                    field(ui, label, option)
                }
            } else {
                let mut n = option.parse::<i32>().unwrap_or(100);
                controls::number(
                    ui,
                    label,
                    &mut n,
                    t["number"][0].as_i64().unwrap() as i32,
                    t["number"][1].as_i64().unwrap() as i32,
                );
                *option = n.to_string();
            }
        }
        if *option != original_option || f.quality != original_quality {
            self.paths.clear();
        }
        if invalid {
            ui.colored_label(
                RED,
                tr(
                    en,
                    "Zkontroluj odkaz a vybranou službu.",
                    "Check the link and selected platform.",
                ),
            );
        } else if !(id == "frame" && !f.files.is_empty())
            && let Some(hint) = t["hint"].as_str()
        {
            ui.label(
                RichText::new(hint)
                    .color(MUTED)
                    .size(if controls::compact(ui) { 12. } else { 13. }),
            );
        }
        if controls::compact(ui) && self.paths.is_empty() {
            let spare = ui.available_height() - 44.;
            if spare > 0. {
                ui.add_space(spare);
            }
        }
        let start = ui
            .add_enabled_ui(
                !self.busy
                    && !invalid
                    && if file {
                        !f.files.is_empty()
                    } else {
                        !f.input.trim().is_empty()
                    },
                |ui| {
                    primary(
                        ui,
                        t["action"].as_str().unwrap_or(tr(en, "Převést", "Convert")),
                    )
                },
            )
            .inner;
        if start {
            let sources = if file {
                f.files
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
            } else {
                vec![f.input.clone()]
            };
            let kind = id.to_owned();
            let option = if id == "mega" {
                format!("{}:{}", option, f.quality)
            } else {
                option.clone()
            };
            let output = self.p.folder.clone();
            self.work(move |cancel| {
                let mut paths = vec![];
                let mut error = String::new();
                if kind == "paper" && option == "to-pdf" && sources.iter().all(|source| {
                    Path::new(source).extension().is_some_and(|ext| matches!(
                        ext.to_string_lossy().to_ascii_lowercase().as_str(),
                        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp"
                    ))
                }) {
                    return match quant::document::office_batch(
                        &sources.iter().map(PathBuf::from).collect::<Vec<_>>(),
                        &output,
                        cancel,
                    ) {
                        Ok(paths) => (paths, String::new()),
                        Err(e) => (vec![], e),
                    };
                }
                for source in sources {
                    if kind == "voicesplit" {
                        return match quant::workshop::separate(
                            Path::new(&source), &output, &dir().join("Models"), option == "three", cancel,
                        ) {
                            Ok(files)=>(files,String::new()),
                            Err(e)=>(vec![],e),
                        };
                    }
                    if cancel.load(SeqCst) {
                        break;
                    }
                    match engine::process_many(
                        engine::Job {
                            kind: kind.clone(),
                            option: option.clone(),
                            source,
                        },
                        &output,
                        cancel,
                    ) {
                        Ok(p) => paths.extend(p),
                        Err(e) if e == "fit-limit" => error = tr(
                            en,
                            "Na tak dlouhé video je limit příliš nízký. Zvyš počet MB.",
                            "This video needs a higher size limit. Increase the MB value.",
                        ).into(),
                        Err(e) => error = e,
                    }
                }
                (paths, error)
            });
        }
        if !self.paths.is_empty() {
            ui.colored_label(
                green(),
                tr(
                    en,
                    "Výsledek · kliknutím zobrazíš ve složce",
                    "Result · click to show in folder",
                ),
            );
        }
        for p in &self.paths {
            let (r, resp) = ui.allocate_exact_size(
                vec2(ui.available_width(), if small { 38. } else { 50. }),
                Sense::click(),
            );
            let over = ui.ctx().animate_bool(resp.id.with("over"), resp.hovered());
            ui.painter().rect(
                r,
                8,
                FIELD.lerp_to_gamma(LINE, over),
                Stroke::new(1.0_f32, LINE),
                StrokeKind::Inside,
            );
            self.icon(
                ui.painter(),
                "check",
                r.left_center() + vec2(19., 0.),
                16.,
                green(),
            );
            self.icon(
                ui.painter(),
                "folder",
                r.right_center() - vec2(21., 0.),
                17.,
                TEXT,
            );
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            let g = controls::single_line(
                ui,
                &name,
                controls::font(if small { 13. } else { 14. }, true),
                TEXT,
                r.width() - 78.,
            );
            ui.painter()
                .galley(r.left_center() + vec2(36., -g.size().y / 2.), g, TEXT);
            controls::tooltip(&resp, &p.to_string_lossy());
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
                && let Err(e) = system::explore(p, true)
            {
                self.notice = record::message(self.p.en, &e)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transforms() {
        for (id, s, m, n, out) in [
            ("count", "a b", "", 0., "3 characters · 2 words · 1 line"),
            ("case", "a", "ABC", 0., "A"),
            ("lines", "a\nb\na", "Unique", 0., "a\nb"),
            ("b64", "YQ==", "Decode", 0., "a"),
            ("json", " [7] ", "Minify", 0., "[7]"),
            (
                "case",
                "don't STOP, it’s 'fine'",
                "Abc",
                0.,
                "Don't Stop, It’s 'Fine'",
            ),
            (
                "json",
                r#"{"b": 12345678901234567890123, "a": [ ], "c": "x\" { : , y"}"#,
                "Minify",
                0.,
                r#"{"b":12345678901234567890123,"a":[],"c":"x\" { : , y"}"#,
            ),
            (
                "json",
                r#"{"b":[1,{}],"a":null}"#,
                "Pretty",
                0.,
                "{\n  \"b\": [\n    1,\n    {}\n  ],\n  \"a\": null\n}",
            ),
            ("urlencode", "x& y", "Encode", 0., "x%26%20y"),
            ("color", "255,0,9", "", 0., "#FF0009 · rgb(255, 0, 9)"),
            (
                "percent",
                "300",
                "",
                1.,
                "1 % → 3\nDiscounted → 297\nIncreased → 303",
            ),
        ] {
            assert_eq!(transform(id, s, m, n, true).unwrap(), out, "{}", id)
        }
        assert_eq!(transform("password", "", "", 18., true).unwrap().len(), 18);
        assert!(
            transform("epoch", "0", "", 0., true)
                .unwrap()
                .contains("1970")
        );
        assert!(
            transform("units", "1", "MB", 0., true)
                .unwrap()
                .contains("1000 KB")
        );
        assert!(transform("b64", "??", "Decode", 0., true).is_none());
        assert!(transform("json", "{\"a\":1,}", "Pretty", 0., true).is_none());
    }
}

#[cfg(test)]
impl Form {
    pub fn sample_point(&self) -> ((u32, u32), f32, Vec2) {
        let ph = self.photo.as_ref().unwrap();
        (ph.xy, ph.lens.scale, ph.lens.center)
    }
    pub fn sample(&mut self, ctx: &Context) {
        let pixels = image::RgbaImage::from_fn(160, 100, |x, y| {
            image::Rgba([(x + 50) as u8, (y + 75) as u8, 190, 255])
        });
        self.photo = Some(Photo {
            texture: ctx.load_texture(
                "sample",
                ColorImage::from_rgba_unmultiplied([160, 100], &pixels),
                Default::default(),
            ),
            pixels,
            xy: (80, 50),
            lens: Default::default(),
            colors: vec![],
        });
        self.files = vec!["Sample.png".into()];
    }
}

#[test]
fn preview_two_moments() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("náhled.mp4");
    assert!(
        engine::hidden(std::process::Command::new(engine::tool("ffmpeg.exe")))
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x90:rate=20:duration=2",
                "-an",
                "-c:v",
                "libx264"
            ])
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let first = preview_frame(&path, 0).unwrap();
    let next = preview_frame(&path, 110).unwrap();
    assert_eq!(first.size, [640, 360]);
    assert_ne!(first.pixels, next.pixels);
}
