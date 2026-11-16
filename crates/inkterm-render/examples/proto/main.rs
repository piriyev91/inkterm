//! Inkterm M0 look prototype (SPEC 11, M0).
//!
//! Window: `cargo run -p inkterm-render --example proto` (or `just proto`).
//! Headless: `... --example proto -- --shot out.png [--cursor x,y] [--style s] [--theme t]
//! [--preset spec|ref] [--set NAME=VALUE]... [--plain] [--lamp-off] [--reading] [--font name] [--scale 2] [--cols 100 --rows 30]
//! [--compare ref.webp compare.png]`; `--fonts-side-by-side out.png`; `--bench`.

mod fonts;
mod headless;
mod sample;
mod state;
mod window;

use std::path::PathBuf;
use std::process::ExitCode;

use inkterm_render::model::look::{InkStyle, Preset, ThemeKind};

use crate::headless::Headless;
use crate::state::Proto;

#[derive(Default)]
struct Args {
    shot: Option<PathBuf>,
    compare: Option<(PathBuf, PathBuf)>,
    fonts_side_by_side: Option<PathBuf>,
    bench: bool,
    cursor: Option<(u32, u32)>,
    scale: Option<f32>,
    cols: Option<u32>,
    rows: Option<u32>,
    keys: Vec<String>,
}

const USAGE: &str =
    "usage: proto [--shot OUT.png] [--compare REF OUT.png] [--fonts-side-by-side OUT.png] [--bench]
             [--cursor COL,ROW] [--style fresh|seasoned|worn|clean] [--theme lamp|daylight]
             [--preset spec|ref] [--set NAME=VALUE]... [--plain] [--lamp-off] [--no-flicker] [--reading] [--font NAME] [--scale S]
             [--cols N] [--rows N] [--keys K1,K2,...]";

fn parse(proto: &mut Proto) -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    let need = |it: &mut dyn Iterator<Item = String>, flag: &str| {
        it.next().ok_or_else(|| format!("{flag} needs a value"))
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--shot" => a.shot = Some(PathBuf::from(need(&mut it, &arg)?)),
            "--compare" => {
                let r = PathBuf::from(need(&mut it, &arg)?);
                let o = PathBuf::from(need(&mut it, &arg)?);
                a.compare = Some((r, o));
            }
            "--fonts-side-by-side" => {
                a.fonts_side_by_side = Some(PathBuf::from(need(&mut it, &arg)?));
            }
            "--bench" => a.bench = true,
            "--cursor" => {
                let v = need(&mut it, &arg)?;
                let (x, y) = v.split_once(',').ok_or("--cursor takes COL,ROW")?;
                let x = x.trim().parse().map_err(|_| "bad --cursor column")?;
                let y = y.trim().parse().map_err(|_| "bad --cursor row")?;
                a.cursor = Some((x, y));
            }
            "--style" => {
                let v = need(&mut it, &arg)?;
                proto.look.style =
                    InkStyle::parse(&v).ok_or_else(|| format!("unknown style {v}"))?;
            }
            "--theme" => {
                let v = need(&mut it, &arg)?;
                proto.look.theme =
                    ThemeKind::parse(&v).ok_or_else(|| format!("unknown theme {v}"))?;
            }
            "--preset" => {
                let v = need(&mut it, &arg)?;
                let p = Preset::parse(&v).ok_or_else(|| format!("unknown preset {v}"))?;
                proto.set_preset(p);
            }
            "--set" => {
                let v = need(&mut it, &arg)?;
                set_param(proto, &v)?;
            }
            "--plain" => proto.look.plain = true,
            "--lamp-off" => proto.look.lamp_enabled = Some(false),
            "--no-flicker" => proto.look.flicker_on = false,
            "--reading" => proto.reading = true,
            "--font" => {
                let v = need(&mut it, &arg)?;
                proto.font_idx = fonts::find(&v).ok_or_else(|| format!("unknown font {v}"))?;
            }
            "--scale" => a.scale = Some(need(&mut it, &arg)?.parse().map_err(|_| "bad --scale")?),
            "--cols" => a.cols = Some(need(&mut it, &arg)?.parse().map_err(|_| "bad --cols")?),
            "--rows" => a.rows = Some(need(&mut it, &arg)?.parse().map_err(|_| "bad --rows")?),
            "--keys" => {
                a.keys = need(&mut it, &arg)?
                    .split(',')
                    .map(|k| k.trim().to_owned())
                    .collect();
            }
            "-h" | "--help" => return Err(USAGE.to_owned()),
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    Ok(a)
}

/// `--set name=value` for the lamp parameters of SPEC 3.3 and `vignette`.
fn set_param(proto: &mut Proto, kv: &str) -> Result<(), String> {
    let (k, v) = kv.split_once('=').ok_or("--set takes NAME=VALUE")?;
    let v: f32 = v.trim().parse().map_err(|_| format!("bad value in {kv}"))?;
    let l = &mut proto.look.lamp;
    match k.trim() {
        "coverage" => l.coverage = v,
        "brightness" => l.brightness = v,
        "warmth" => l.warmth = v,
        "ambient" => l.ambient = v,
        "drop" => l.drop = v,
        "half_angle" => l.half_angle = v,
        "edge" => l.edge = v,
        "core_radius" => l.core_radius = v,
        "band_height" => l.band_height = v,
        "spill" => l.spill = v,
        "below_ratio" => l.below_ratio = v,
        "tail" => l.tail = v,
        "flicker" => l.flicker = v,
        "follow_ms" => l.follow_ms = v,
        "vignette" => proto.look.vignette = Some(v),
        other => return Err(format!("unknown parameter {other}")),
    }
    proto.look.lamp.clamp();
    Ok(())
}

fn run() -> Result<(), String> {
    let mut proto = Proto::new();
    let args = parse(&mut proto)?;
    let scale = args.scale.unwrap_or(2.0).clamp(1.0, 4.0);
    let cols = args.cols.unwrap_or(100).clamp(10, 400);
    let rows = args.rows.unwrap_or(30).clamp(5, 200);
    if let Some(out) = &args.fonts_side_by_side {
        headless::fonts_side_by_side(&proto, scale, cols, args.rows.unwrap_or(16), out)?;
        println!("wrote {}", out.display());
    }
    if args.bench {
        let mut h = Headless::new(proto.font_idx, scale)?;
        println!("adapter: {}", h.adapter_info());
        println!(
            "| grid | lamp-only CPU med/p95 ms | of which ink map update+upload | lamp-only GPU pass B (timestamps) med/p95 ms | lamp-only wall ms/frame, 300 frames back-to-back | full redraw CPU med/p95 ms | full redraw GPU A+B (timestamps) med/p95 ms | full redraw wall ms/frame |"
        );
        println!("|---|---|---|---|---|---|---|---|");
        for (c, r) in [(100, 30), (200, 60)] {
            h.bench(&mut proto, c, r, 300);
        }
    }
    if args.shot.is_some() || args.compare.is_some() {
        let mut h = Headless::new(proto.font_idx, scale)?;
        if let Some(c) = args.cursor {
            proto.cursor = c;
        }
        let img = h.render(&mut proto, cols, rows, args.cursor.is_some())?;
        if let Some(out) = &args.shot {
            headless::save(&img, out)?;
            println!(
                "wrote {} ({})",
                out.display(),
                proto.describe(fonts::CANDIDATES[proto.font_idx].name)
            );
        }
        if let Some((reference, out)) = &args.compare {
            // reference | "spec" preset | "ref" preset, other settings as given.
            let mut shots = Vec::new();
            for preset in [Preset::Spec, Preset::Ref] {
                let mut p = Proto::new();
                p.look = proto.look;
                p.font_idx = proto.font_idx;
                p.cursor = proto.cursor;
                p.reading = proto.reading;
                p.set_preset(preset);
                shots.push(h.render(&mut p, cols, rows, args.cursor.is_some())?);
            }
            headless::compare(&shots, reference, out)?;
            println!(
                "wrote {} (reference | spec preset | ref preset)",
                out.display()
            );
        }
    }
    if args.shot.is_none()
        && args.compare.is_none()
        && args.fonts_side_by_side.is_none()
        && !args.bench
    {
        window::run(proto, args.keys)?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
