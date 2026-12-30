//! Debug-only hooks that run the real Settings window offscreen (never ordered front, so
//! nothing is shown):
//!
//! - `inkterm --settings-selftest DIR` (T-SET `set_offscreen_window_writes_file`, run by
//!   `tests/settings_e2e.rs`): a real `NSWindow` on a temp config file in `DIR`; `sendAction`
//!   on its switches, sliders, fields and buttons; prints `PASS name` / `FAIL name: why`.
//! - `inkterm --render-settings DIR` (T-SET `set_render_sections`): one PNG per section at 1x
//!   and 2x, plus the states a reviewer needs (dimmed rows, error banners, the kitty sheet).
//!   Not part of the default test run.
//!
//! Neither touches the user's config, session or sockets: the config is a file in `DIR`, the
//! reload sink only counts, no hotkey is registered and no sound is played.

use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;

use inkterm_config::rows::{self, Control, Section};
use inkterm_config::schema::Config;
use inkterm_config::settings::Notes;
use inkterm_config::store::Policy;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAccessibility as _, NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSControl,
    NSControlStateValueOff, NSControlStateValueOn, NSDeviceRGBColorSpace, NSResponder, NSView,
};
use objc2_foundation::{NSDictionary, NSString};

mod audit;

use super::build::Controls;
use super::logic::Recorded;
use super::{Deps, SettingsWindow};

/// What the stand-in callbacks recorded.
#[derive(Default)]
struct Spy {
    reloads: Cell<u32>,
    wrote: RefCell<Vec<String>>,
    opened: Cell<u32>,
    claude_toggles: Cell<u32>,
    samples: RefCell<Vec<(inkterm_audio::Pack, f32)>>,
    suspends: RefCell<Vec<bool>>,
    kitty_asked: Cell<u32>,
    /// What the confirmation sheet answers.
    kitty_answer: Cell<bool>,
    /// The drag previews: `(key, value)` in order.
    previews: RefCell<Vec<(String, inkterm_config::schema::Val)>>,
    /// The drag ends: `None` when the write was made, `Some(reason)` when it was not.
    preview_ends: RefCell<Vec<Option<String>>>,
}

fn rig(dir: &Path, text: &str, spy: &Rc<Spy>) -> Result<(SettingsWindow, PathBuf), String> {
    use std::os::unix::fs::PermissionsExt as _;
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    let _app = NSApplication::sharedApplication(mtm);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("inkterm.toml");
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    let last_good =
        inkterm_config::load_file(&path).map_or_else(|_| Config::default(), |l| l.config);
    let s = spy;
    let deps = Deps {
        path: path.clone(),
        policy: Policy {
            uid: inkterm_macos::macos::effective_uid(),
        },
        last_good,
        reload: {
            let s = Rc::clone(s);
            Box::new(move |_r, _b| s.reloads.set(s.reloads.get() + 1))
        },
        wrote: {
            let s = Rc::clone(s);
            Box::new(move |k| s.wrote.borrow_mut().push(k.to_owned()))
        },
        preview: {
            let s = Rc::clone(s);
            Box::new(move |k, v| s.previews.borrow_mut().push((k.to_owned(), v.clone())))
        },
        preview_end: {
            let s = Rc::clone(s);
            Box::new(move |e| s.preview_ends.borrow_mut().push(e))
        },
        open_config: {
            let s = Rc::clone(s);
            Box::new(move || s.opened.set(s.opened.get() + 1))
        },
        play_sample: {
            let s = Rc::clone(s);
            Box::new(move |p, v| s.samples.borrow_mut().push((p, v)))
        },
        suspend_hotkey: {
            let s = Rc::clone(s);
            Box::new(move |on| s.suspends.borrow_mut().push(on))
        },
        claude_resume: {
            let s = Rc::clone(s);
            Box::new(move |act| {
                if act {
                    s.claude_toggles.set(s.claude_toggles.get() + 1);
                }
                Ok(if s.claude_toggles.get() % 2 == 1 {
                    crate::claude_hooks::State::Enabled
                } else {
                    crate::claude_hooks::State::NotEnabled
                })
            })
        },
        confirm_kitty: {
            let s = Rc::clone(s);
            Box::new(move |_w, done| {
                s.kitty_asked.set(s.kitty_asked.get() + 1);
                done(s.kitty_answer.get());
            })
        },
        // The checks read the file right after a control fires: the writes run inline.
        post: None,
    };
    Ok((SettingsWindow::new(mtm, deps), path))
}

/// `(lines only in old, lines only in new)` of two texts, counting repeated lines.
fn changed(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let mut left: Vec<&str> = new.lines().collect();
    let mut gone = Vec::new();
    for l in old.lines() {
        match left.iter().position(|x| *x == l) {
            Some(p) => {
                left.remove(p);
            }
            None => gone.push(l.to_owned()),
        }
    }
    // What the new text has beyond the old one, in order.
    let mut rest: Vec<&str> = old.lines().collect();
    let mut added = Vec::new();
    for l in new.lines() {
        match rest.iter().position(|x| *x == l) {
            Some(p) => {
                rest.remove(p);
            }
            None => added.push(l.to_owned()),
        }
    }
    (gone, added)
}

thread_local! {
    static KEY_NOTED: Cell<bool> = const { Cell::new(false) };
}

type Check = (String, Result<(), String>);

fn expect(out: &mut Vec<Check>, name: &str, ok: bool, why: impl FnOnce() -> String) {
    out.push((name.to_owned(), if ok { Ok(()) } else { Err(why()) }));
}

const START: &str = "# my config\n[bell]\nvisual = true # keep\n[font]\nsize = 14\n[sound]\nenabled = true\nvolume = 0.5\n[lamp]\nenabled = true\n[hotkey_window]\nenabled = true\n";

/// Sends the control's own action, as a click or a drag step does.
fn fire(c: &NSControl) -> bool {
    // SAFETY: the action and target are what the window wired onto this very control.
    unsafe { c.sendAction_to(c.action(), c.target().as_deref()) }
}

fn label_of(v: &NSView) -> String {
    v.accessibilityLabel()
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn row_index(key: &str) -> usize {
    rows::ROWS.iter().position(|r| r.key == key).unwrap_or(0)
}

#[allow(
    clippy::too_many_lines,
    reason = "one scenario, in the order a user does it"
)]
fn exercise(dir: &Path) -> Result<Vec<Check>, String> {
    let spy = Rc::new(Spy::default());
    let mut out = Vec::new();
    let (sw, path) = rig(&dir.join("main"), START, &spy)?;
    let inner = &sw.inner;
    let read = || std::fs::read_to_string(&path).unwrap_or_default();

    // Accessibility: every control has a non-empty label equal to its row label; chips carry
    // their colour names.
    let mut bad = Vec::new();
    let mut controls = 0;
    for r in inner.ui().rows.iter().flatten() {
        let label = r.row.label;
        let views: Vec<(String, String)> = match &r.controls {
            Controls::Toggle(c) => vec![(label.into(), label_of(c))],
            Controls::Segmented(c) => vec![(label.into(), label_of(c))],
            Controls::Slider { slider, .. } => vec![(label.into(), label_of(slider))],
            Controls::Number { field, .. } => vec![(label.into(), label_of(field))],
            Controls::Select { popup, .. } => vec![(label.into(), label_of(popup))],
            Controls::Colour(c) => vec![(label.into(), label_of(c))],
            Controls::Text(c) => vec![(label.into(), label_of(c))],
            Controls::Shortcut(c) | Controls::Button(c) => vec![(label.into(), label_of(c))],
            Controls::Swatches { chips, .. } => {
                let Control::Swatches(sw) = r.row.control else {
                    continue;
                };
                chips
                    .iter()
                    .enumerate()
                    .map(|(i, c)| (sw.get(i).map_or("Custom", |s| s.0).to_owned(), label_of(c)))
                    .collect()
            }
        };
        for (want, have) in views {
            controls += 1;
            if have.is_empty() || have != want {
                bad.push(format!("{}: {have:?} != {want:?}", r.row.key));
            }
        }
    }
    expect(
        &mut out,
        "accessibility_labels",
        bad.is_empty() && controls > 100,
        || format!("{controls} controls, bad: {bad:?}"),
    );

    // A switch: one line changes, the trailing comment stays, the reload fires once.
    let before = read();
    if let Some(Controls::Toggle(c)) = inner.row_ui_for("bell.visual").map(|r| &r.controls) {
        c.set_state(NSControlStateValueOff);
        fire(c);
    }
    let (gone, added) = changed(&before, &read());
    expect(
        &mut out,
        "switch_writes_one_line",
        gone == ["visual = true # keep"] && added == ["visual = false # keep"],
        || format!("removed {gone:?} added {added:?}"),
    );
    expect(
        &mut out,
        "switch_reloads_once",
        spy.reloads.get() == 1,
        || format!("{} reloads", spy.reloads.get()),
    );
    expect(
        &mut out,
        "write_reports_the_key_for_runtime_overrides",
        *spy.wrote.borrow() == ["bell.visual"],
        || format!("{:?}", spy.wrote.borrow()),
    );

    // A slider: the stepped value, one line, one more reload.
    let before = read();
    if let Some(Controls::Slider { slider, .. }) =
        inner.row_ui_for("font.size").map(|r| &r.controls)
    {
        slider.setDoubleValue(15.2);
        fire(slider);
    }
    let (gone, added) = changed(&before, &read());
    expect(
        &mut out,
        "slider_writes_stepped_value",
        gone == ["size = 14"] && added == ["size = 15.0"],
        || format!("removed {gone:?} added {added:?}"),
    );
    expect(
        &mut out,
        "slider_reloads_once_more",
        spy.reloads.get() == 2,
        || format!("{} reloads", spy.reloads.get()),
    );

    // A typed value outside the schema range: clamped, written, the warning under the row.
    let before = read();
    if let Some(Controls::Slider { field, .. }) = inner.row_ui_for("font.size").map(|r| &r.controls)
    {
        field.setStringValue(&NSString::from_str("500"));
        fire(field);
    }
    let (_, added) = changed(&before, &read());
    let warn = inner
        .row_ui_for("font.size")
        .map(|r| r.warn.stringValue().to_string())
        .unwrap_or_default();
    expect(
        &mut out,
        "typed_value_is_clamped_with_the_loader_warning",
        added == ["size = 96.0"] && warn == "`font.size` = 500 is outside 4..96; using 96",
        || format!("added {added:?} warn {warn:?}"),
    );
    // Not a number: nothing written, the field returns to the file value.
    let before = read();
    let reloads = spy.reloads.get();
    if let Some(Controls::Slider { field, .. }) = inner.row_ui_for("font.size").map(|r| &r.controls)
    {
        field.setStringValue(&NSString::from_str("abc"));
        fire(field);
    }
    let shown = match inner.row_ui_for("font.size").map(|r| &r.controls) {
        Some(Controls::Slider { field, .. }) => field.stringValue().to_string(),
        _ => String::new(),
    };
    expect(
        &mut out,
        "not_a_number_is_not_written",
        read() == before && spy.reloads.get() == reloads && shown == "96 pt",
        || format!("field {shown:?}"),
    );

    // Dimmed rows: Typing sounds on, the volume row is enabled; off, it is dimmed and disabled.
    let alpha = |key: &str| inner.row_ui_for(key).map_or(-1.0, |r| r.root.alphaValue());
    expect(
        &mut out,
        "enabled_row_is_opaque",
        (alpha("sound.volume") - 1.0).abs() < 1e-9,
        || format!("{}", alpha("sound.volume")),
    );
    if let Some(Controls::Toggle(c)) = inner.row_ui_for("sound.enabled").map(|r| &r.controls) {
        c.set_state(NSControlStateValueOff);
        fire(c);
    }
    let dim = alpha("sound.volume");
    let vol_enabled = match inner.row_ui_for("sound.volume").map(|r| &r.controls) {
        Some(Controls::Slider { slider, .. }) => slider.isEnabled(),
        _ => true,
    };
    let play_row = inner.ui().rows.iter().flatten().find(|r| {
        matches!(
            r.row.control,
            Control::Button(rows::ButtonAction::PlaySample)
        )
    });
    let play_enabled = play_row.is_some_and(|r| match &r.controls {
        Controls::Button(b) => b.isEnabled(),
        _ => true,
    });
    expect(
        &mut out,
        "dimmed_row_is_disabled",
        (dim - super::logic::palette::DIMMED_ALPHA).abs() < 1e-9 && !vol_enabled && !play_enabled,
        || format!("alpha {dim} enabled {vol_enabled} play {play_enabled}"),
    );

    // Play sample while enabled: the shown (not yet written) pack and volume.
    if let Some(Controls::Toggle(c)) = inner.row_ui_for("sound.enabled").map(|r| &r.controls) {
        c.set_state(NSControlStateValueOn);
        fire(c);
    }
    if let Some(Controls::Select { popup, .. }) =
        inner.row_ui_for("sound.pack").map(|r| &r.controls)
    {
        popup.selectItemAtIndex(1); // Typewriter, not written
    }
    if let Some(Controls::Slider { slider, .. }) =
        inner.row_ui_for("sound.volume").map(|r| &r.controls)
    {
        slider.setDoubleValue(0.25);
    }
    if let Some(r) = play_row
        && let Controls::Button(b) = &r.controls
    {
        fire(b);
    }
    expect(
        &mut out,
        "play_sample_uses_the_shown_pack_and_volume",
        *spy.samples.borrow() == [(inkterm_audio::Pack::Typewriter, 0.25)],
        || format!("{:?}", spy.samples.borrow()),
    );
    expect(
        &mut out,
        "play_sample_wrote_nothing",
        !read().contains("typewriter"),
        read,
    );

    // Weather (docs/specs/weather.md): the Appearance segments write `effects.weather` at once.
    let before = read();
    if let Some(Controls::Segmented(c)) = inner.row_ui_for("effects.weather").map(|r| &r.controls) {
        c.set_selected_segment(1);
        fire(c);
    }
    let (_, added) = changed(&before, &read());
    expect(
        &mut out,
        "weather_row_writes_effects_weather",
        added.iter().any(|l| l == "weather = \"rain\""),
        || format!("added {added:?}"),
    );

    // The kitty sheet: Cancel writes nothing and the switch goes back; Turn On writes.
    spy.kitty_answer.set(false);
    let before = read();
    let reloads = spy.reloads.get();
    if let Some(Controls::Toggle(c)) = inner
        .row_ui_for("images.kitty_file_transfer")
        .map(|r| &r.controls)
    {
        c.set_state(NSControlStateValueOn);
        fire(c);
    }
    let state_after_cancel = match inner
        .row_ui_for("images.kitty_file_transfer")
        .map(|r| &r.controls)
    {
        Some(Controls::Toggle(c)) => c.state(),
        _ => NSControlStateValueOn,
    };
    expect(
        &mut out,
        "kitty_cancel_writes_nothing",
        spy.kitty_asked.get() == 1
            && read() == before
            && spy.reloads.get() == reloads
            && state_after_cancel == NSControlStateValueOff,
        || {
            format!(
                "asked {} state {state_after_cancel:?}",
                spy.kitty_asked.get()
            )
        },
    );
    spy.kitty_answer.set(true);
    if let Some(Controls::Toggle(c)) = inner
        .row_ui_for("images.kitty_file_transfer")
        .map(|r| &r.controls)
    {
        c.set_state(NSControlStateValueOn);
        fire(c);
    }
    expect(
        &mut out,
        "kitty_turn_on_writes",
        spy.kitty_asked.get() == 2 && read().contains("kitty_file_transfer = true"),
        read,
    );
    let asked = spy.kitty_asked.get();
    if let Some(Controls::Toggle(c)) = inner
        .row_ui_for("images.kitty_file_transfer")
        .map(|r| &r.controls)
    {
        c.set_state(NSControlStateValueOff);
        fire(c);
    }
    expect(
        &mut out,
        "kitty_off_needs_no_confirmation",
        spy.kitty_asked.get() == asked && read().contains("kitty_file_transfer = false"),
        read,
    );

    // Default removes the key.
    let before = read();
    if let Some(r) = inner.row_ui_for("lamp.enabled")
        && let Some(d) = &r.default_button
    {
        fire(d);
    }
    let (gone, added) = changed(&before, &read());
    expect(
        &mut out,
        "default_removes_the_key",
        gone == ["enabled = true"] && added.is_empty(),
        || format!("removed {gone:?} added {added:?}"),
    );

    // Open config file: the row's button runs the open callback.
    if let Some(r) = inner.ui().rows.iter().flatten().find(|r| {
        matches!(
            r.row.control,
            Control::Button(rows::ButtonAction::OpenConfig)
        )
    }) && let Controls::Button(b) = &r.controls
    {
        fire(b);
    }
    expect(
        &mut out,
        "open_config_file_button",
        spy.opened.get() == 1,
        || format!("{}", spy.opened.get()),
    );

    // Claude resume (D-SS-63): the title says what a press does; a press switches and retitles.
    let claude = || {
        inner
            .ui()
            .rows
            .iter()
            .flatten()
            .find_map(|r| match (&r.row.control, &r.controls) {
                (Control::Button(rows::ButtonAction::ClaudeResume), Controls::Button(b)) => {
                    Some(b.clone())
                }
                _ => None,
            })
    };
    let title = |b: &objc2_app_kit::NSButton| b.title().to_string();
    let before = claude().map(|b| title(&b));
    if let Some(b) = claude() {
        fire(&b);
    }
    let after = claude().map(|b| title(&b));
    expect(
        &mut out,
        "claude_resume_button_switches",
        before.as_deref() == Some("Enable Claude resume")
            && after.as_deref() == Some("Remove Claude resume")
            && spy.claude_toggles.get() == 1,
        || {
            format!(
                "{before:?} -> {after:?}, {} presses",
                spy.claude_toggles.get()
            )
        },
    );

    // Sections: Cmd+] / Cmd+[ step and stop at the ends.
    sw.step_section(1);
    let two = sw.section() == Section::Appearance;
    sw.step_section(-1);
    sw.step_section(-1);
    expect(
        &mut out,
        "section_steps_clamp",
        two && sw.section() == Section::General,
        || format!("{:?}", sw.section()),
    );

    // The keyboard focus ring follows the section: the selected item is the key view.
    let key_view_is = |section: Section| -> bool {
        let Some(i) = Section::ALL.iter().position(|s| *s == section) else {
            return false;
        };
        let (Some(b), Some(fr)) = (inner.ui().sidebar.get(i), inner.window.firstResponder()) else {
            return false;
        };
        let item: &NSResponder = b;
        std::ptr::eq(&raw const *fr, &raw const *item) && b.isAccessibilitySelected()
    };
    let picked = Section::Appearance;
    if let Some(b) = Section::ALL
        .iter()
        .position(|s| *s == picked)
        .and_then(|i| inner.ui().sidebar.get(i))
    {
        fire(b);
    }
    let picked_ok = inner.section.get() == picked && key_view_is(picked);
    sw.step_section(1);
    let stepped_ok = key_view_is(sw.section());
    expect(
        &mut out,
        "focus_ring_follows_the_section",
        picked_ok && stepped_ok,
        || format!("picked {picked_ok} stepped {stepped_ok}"),
    );
    inner.show_section(Section::General);

    // The recorder: starting suspends the hotkey, ending restores it (once); a recorded chord
    // is written in config syntax.
    inner.begin_recording(row_index("hotkey_window.key"));
    let started = spy.suspends.borrow().clone();
    inner.end_recording(Some(Recorded::Cancel));
    inner.end_recording(None);
    expect(
        &mut out,
        "recorder_suspends_and_restores_hotkey",
        started == [true] && *spy.suspends.borrow() == [true, false],
        || format!("{started:?} {:?}", spy.suspends.borrow()),
    );
    inner.begin_recording(row_index("hotkey_window.key"));
    let chord = inkterm_config::keys::Chord::parse("ctrl+grave")?;
    inner.end_recording(Some(Recorded::Chord(chord, None)));
    expect(
        &mut out,
        "recorded_chord_is_written",
        read().contains("key = \"ctrl+grave\""),
        read,
    );

    // Colours: a Display P3 pick is written as its sRGB value, not as its P3 components.
    let p3 = objc2_app_kit::NSColor::colorWithDisplayP3Red_green_blue_alpha(0.8, 0.4, 0.2, 1.0);
    let hex = super::color_hex(&p3).unwrap_or_default();
    let naive = "#CC6633";
    let plain = super::color_hex(&objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(
        0.8, 0.4, 0.2, 1.0,
    ))
    .unwrap_or_default();
    expect(
        &mut out,
        "colour_is_converted_to_srgb",
        hex.len() == 7 && hex != naive && plain == naive,
        || format!("p3 {hex} srgb {plain}"),
    );

    // The colour well (FR-SET-1): a pale pick gets its 1 px outline even when the well already
    // holds that colour when the row is painted; a dark pick has none.
    {
        use objc2::runtime::AnyObject;
        use objc2::{msg_send, rc::Retained};
        use objc2_app_kit::NSColor;
        let border = |w: &objc2_app_kit::NSColorWell| -> f64 {
            // SAFETY: the well is layer-backed (build.rs); `layer` and `borderWidth` are plain
            // CALayer reads.
            unsafe {
                let layer: Option<Retained<AnyObject>> = msg_send![w, layer];
                layer.map_or(-1.0, |l| msg_send![&*l, borderWidth])
            }
        };
        let (cw, _cpath) = rig(&dir.join("colour"), START, &spy)?;
        let well = match cw
            .inner
            .row_ui(row_index("colors.foreground"))
            .map(|r| &r.controls)
        {
            Some(Controls::Colour(w)) => Some(w.clone()),
            _ => None,
        };
        if let Some(w) = well {
            let pale = super::logic::palette::PAPER;
            w.setColor(&NSColor::colorWithSRGBRed_green_blue_alpha(
                f64::from(pale.0) / 255.0,
                f64::from(pale.1) / 255.0,
                f64::from(pale.2) / 255.0,
                1.0,
            ));
            fire(&w);
            // The panel's trailing write (P-2): the pick is written on idle, then drawn.
            cw.inner.flush_pending();
            let pale_width = border(&w);
            w.setColor(&NSColor::colorWithSRGBRed_green_blue_alpha(
                0.0, 0.0, 0.0, 1.0,
            ));
            fire(&w);
            cw.inner.flush_pending();
            let dark_width = border(&w);
            expect(
                &mut out,
                "colour_well_pale_pick_has_outline",
                (pale_width - 1.0).abs() < 1e-9 && dark_width.abs() < 1e-9,
                || format!("pale border {pale_width}, dark border {dark_width}"),
            );
        } else {
            expect(&mut out, "colour_well_pale_pick_has_outline", false, || {
                "no colour well for colors.foreground".to_owned()
            });
        }
    }

    // A slider drag (P-2): a step previews only, the file keeps its value; the release writes
    // once and ends the preview; a refused release ends it with the reason.
    {
        let (dw, dpath) = rig(&dir.join("drag"), START, &spy)?;
        let idx = row_index("font.size");
        let before = spy.wrote.borrow().len();
        dw.inner
            .drag(idx, inkterm_config::schema::Val::Float(18.0), false);
        let previewed = spy.previews.borrow().last().is_some_and(|(k, v)| {
            k == "font.size" && *v == inkterm_config::schema::Val::Float(18.0)
        });
        let untouched = spy.wrote.borrow().len() == before
            && std::fs::read_to_string(&dpath).unwrap_or_default() == START;
        expect(
            &mut out,
            "drag_step_previews_without_a_file_write",
            previewed && untouched,
            || format!("previewed {previewed}, written {untouched}"),
        );
        let writes_before = spy.wrote.borrow().len();
        dw.inner
            .drag(idx, inkterm_config::schema::Val::Float(18.0), true);
        let wrote_once = spy.wrote.borrow()[writes_before..]
            .iter()
            .filter(|k| *k == "font.size")
            .count()
            == 1
            && std::fs::read_to_string(&dpath)
                .unwrap_or_default()
                .contains("size = 18");
        let ended_ok = spy.preview_ends.borrow().last() == Some(&None);
        expect(
            &mut out,
            "drag_release_writes_once_and_ends_the_preview",
            wrote_once && ended_ok,
            || {
                format!(
                    "written once {wrote_once}, ended without error {ended_ok}; wrote {:?}; file {:?}",
                    spy.wrote.borrow(),
                    std::fs::read_to_string(&dpath).unwrap_or_default()
                )
            },
        );
        // A value the file cannot take: the write is refused, the preview ends with the reason.
        dw.inner.drag(idx, inkterm_config::schema::Val::None, true);
        let failed = spy
            .preview_ends
            .borrow()
            .last()
            .is_some_and(|e| e.as_deref().is_some_and(|r| !r.is_empty()));
        expect(
            &mut out,
            "refused_release_ends_the_preview_with_the_reason",
            failed,
            || format!("ends {:?}", spy.preview_ends.borrow().last()),
        );
    }

    // A profile an outside edit adds, then our own write before the watcher fires: the profile
    // pop-ups list it (P-1: the refill follows the names, not the kind of the refresh).
    {
        let (pw, ppath) = rig(&dir.join("profile-pops"), START, &spy)?;
        let mut text_now = std::fs::read_to_string(&ppath).unwrap_or_default();
        text_now.push_str("[profiles.zz.font]\nsize = 13\n");
        std::fs::write(&ppath, text_now).map_err(|e| e.to_string())?;
        pw.inner.commit(
            &inkterm_config::store::Change::set(
                "bell.visual",
                inkterm_config::schema::Val::Bool(false),
            ),
            None,
        );
        let cfg =
            inkterm_config::load_file(&ppath).map_or_else(|_| Config::default(), |l| l.config);
        pw.refresh(&cfg, Notes::default());
        let listed =
            pw.inner
                .ui()
                .rows
                .iter()
                .flatten()
                .any(|r| match (&r.controls, r.row.control) {
                    (Controls::Select { values, .. }, Control::Select(rows::Options::Profiles)) => {
                        values.borrow().iter().any(|v| v == "zz")
                    }
                    _ => false,
                });
        expect(
            &mut out,
            "profile_popup_lists_the_outside_profile",
            listed,
            || "the outside profile is missing from the pop-ups".to_owned(),
        );
    }

    // The switch and the segments, in the design colours: sampled pixels of an offscreen draw.
    {
        use objc2_app_kit::{NSColor, NSColorSpace, NSEvent, NSEventModifierFlags, NSEventType};
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
        let px = |rep: &NSBitmapImageRep, x: isize, y: isize| -> (i32, i32, i32) {
            let c: Option<objc2::rc::Retained<NSColor>> = rep
                .colorAtX_y(x, y)
                .and_then(|c| c.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()));
            c.map_or((-1, -1, -1), |c| {
                let b = |v: f64| (v * 255.0).round() as i32;
                (
                    b(c.redComponent()),
                    b(c.greenComponent()),
                    b(c.blueComponent()),
                )
            })
        };
        let near = |a: (i32, i32, i32), b: (u8, u8, u8)| {
            (a.0 - i32::from(b.0)).abs() <= 6
                && (a.1 - i32::from(b.1)).abs() <= 6
                && (a.2 - i32::from(b.2)).abs() <= 6
        };
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(38.0, 22.0));
        let sw_on = super::widgets::Switch::new(mtm);
        sw_on.setFrame(frame);
        sw_on.set_state(NSControlStateValueOn);
        let sw_off = super::widgets::Switch::new(mtm);
        sw_off.setFrame(frame);
        let on = bitmap(&sw_on, 1.0)?;
        let off = bitmap(&sw_off, 1.0)?;
        // On: ember track at the left (the knob is at the right); off: pale track at the right.
        let (a, b, k) = (px(&on, 6, 11), px(&off, 32, 11), px(&on, 28, 11));
        // The off track's 1 px border: the topmost row of the track, away from the corners.
        let edge = px(&off, 19, 0);
        let edge_in = px(&off, 19, 1);
        expect(
            &mut out,
            "switch_off_border_colour",
            near(edge, super::widgets::SWITCH_OFF_BORDER)
                || near(edge_in, super::widgets::SWITCH_OFF_BORDER),
            || format!("edge rows {edge:?} {edge_in:?}"),
        );
        expect(
            &mut out,
            "switch_draws_the_design_colours",
            near(a, super::widgets::SWITCH_ON)
                && near(b, super::widgets::SWITCH_OFF)
                && near(k, (255, 255, 255)),
            || format!("on track {a:?} off track {b:?} knob {k:?}"),
        );
        let role = sw_on.accessibilityRole().map(|r| r.to_string());
        let sub = sw_on.accessibilitySubrole().map(|r| r.to_string());
        let value = |s: &super::widgets::Switch| {
            s.accessibilityValue()
                .and_then(|v| v.downcast::<objc2_foundation::NSNumber>().ok())
                .map_or(-1, |n| n.intValue())
        };
        expect(
            &mut out,
            "switch_accessibility_role_and_value",
            role.as_deref() == Some("AXCheckBox")
                && sub.as_deref() == Some("AXSwitch")
                && value(&sw_on) == 1
                && value(&sw_off) == 0,
            || {
                format!(
                    "{role:?} {sub:?} on={} off={}",
                    value(&sw_on),
                    value(&sw_off)
                )
            },
        );
        // Space toggles the row's switch and sends its action: the write path is the same.
        let space = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown,
            NSPoint::new(0.0, 0.0),
            NSEventModifierFlags::empty(),
            0.0,
            0,
            None,
            &NSString::from_str(" "),
            &NSString::from_str(" "),
            false,
            49,
        );
        let before = read();
        let was = match inner.row_ui_for("bell.visual").map(|r| &r.controls) {
            Some(Controls::Toggle(c)) => {
                if let Some(ev) = &space {
                    c.keyDown(ev);
                }
                Some(c.state())
            }
            _ => None,
        };
        let (gone, added) = changed(&before, &read());
        expect(
            &mut out,
            "space_toggles_the_switch_and_writes",
            was == Some(NSControlStateValueOn) && gone.len() == 1 && added.len() == 1,
            || format!("state {was:?} removed {gone:?} added {added:?}"),
        );
        // Segments: the selected one is dark ink, the others the pale track.
        let seg = super::widgets::Segments::new(mtm, &["Auto", "Always", "Never"]);
        seg.set_selected_segment(0);
        seg.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(240.0, 22.0),
        ));
        let rep = bitmap(&seg, 1.0)?;
        let (sel, unsel) = (px(&rep, 60, 4), px(&rep, 150, 4));
        expect(
            &mut out,
            "segments_draw_ink_selection",
            near(sel, super::logic::palette::INK) && !near(unsel, super::logic::palette::INK),
            || format!("selected {sel:?} other {unsel:?}"),
        );
    }

    // The custom controls, deeper: children for assistive technology, keys, mouse, disabled
    // state, a 2x render and the key loop.
    {
        use objc2::msg_send;
        use objc2::rc::Retained;
        use objc2_app_kit::{
            NSBackingStoreType, NSColor, NSColorSpace, NSEvent, NSEventModifierFlags, NSEventType,
            NSWindow, NSWindowStyleMask,
        };
        use objc2_foundation::{NSNumber, NSPoint, NSRect, NSSize};
        let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
        let key = |code: u16| {
            NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                NSEventType::KeyDown, NSPoint::new(0.0, 0.0), NSEventModifierFlags::empty(), 0.0, 0, None,
                &NSString::from_str(" "), &NSString::from_str(" "), false, code,
            )
        };
        let mouse = |kind: NSEventType, win: isize, x: f64, y: f64| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind, NSPoint::new(x, y), NSEventModifierFlags::empty(), 0.0, win, None, 0, 1, 1.0,
            )
        };
        // A window (never shown) that holds `view` as its content.
        let host = |view: &NSView, w: f64, h: f64| -> Retained<NSWindow> {
            // SAFETY: a plain window created on the main thread, never shown.
            let win = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    mtm.alloc(),
                    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, h)),
                    NSWindowStyleMask::Titled,
                    NSBackingStoreType::Buffered,
                    false,
                )
            };
            // SAFETY: the test owns the window for its whole run.
            unsafe { win.setReleasedWhenClosed(false) };
            win.setContentView(Some(view));
            win
        };

        // Children of the real "Tab bar" segments: count, roles, values; pressing child 2.
        let before = read();
        let reloads = spy.reloads.get();
        let (n, roles, values, pressed, sel) =
            match inner.row_ui_for("window.tab_bar").map(|r| &r.controls) {
                Some(Controls::Segmented(c)) => {
                    let kids = c
                        .accessibilityChildren()
                        .map(|k| k.to_vec())
                        .unwrap_or_default();
                    let mut roles = Vec::new();
                    let mut values = Vec::new();
                    for k in &kids {
                        // SAFETY: plain accessibility getters on the element.
                        let r: Option<Retained<NSString>> =
                            unsafe { msg_send![&**k, accessibilityRole] };
                        // SAFETY: a plain accessibility getter on the element.
                        let v: Option<Retained<NSNumber>> =
                            unsafe { msg_send![&**k, accessibilityValue] };
                        roles.push(r.map(|r| r.to_string()).unwrap_or_default());
                        values.push(v.map_or(-1, |v| v.intValue()));
                    }
                    let pressed = kids.get(2).is_some_and(|k| {
                        // SAFETY: the element's own press action.
                        unsafe { msg_send![&**k, accessibilityPerformPress] }
                    });
                    (kids.len(), roles, values, pressed, c.selected_segment())
                }
                _ => (0, Vec::new(), Vec::new(), false, -1),
            };
        let (_, added) = changed(&before, &read());
        expect(
            &mut out,
            "segments_children_roles_values_and_press",
            n == 3
                && roles.iter().all(|r| r == "AXRadioButton")
                && values == [1, 0, 0]
                && pressed
                && sel == 2
                && added.iter().any(|l| l.contains("tab_bar = \"never\""))
                && spy.reloads.get() == reloads + 1,
            || {
                format!(
                    "n {n} roles {roles:?} values {values:?} pressed {pressed} sel {sel} added {added:?}"
                )
            },
        );

        // Keys and mouse on a fresh control; hit testing by segment rect.
        let seg = super::widgets::Segments::new(mtm, &["Auto", "Always", "Never"]);
        seg.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(240.0, 22.0),
        ));
        let win = host(&seg, 240.0, 22.0);
        let num = win.windowNumber();
        let press = |code: u16| {
            if let Some(e) = key(code) {
                seg.keyDown(&e);
            }
            seg.selected_segment()
        };
        let path = [press(123), press(124), press(124), press(124), press(123)];
        let r2 = seg.segment_rect(2).unwrap_or_default();
        if let Some(e) = mouse(NSEventType::LeftMouseDown, num, r2.origin.x + 5.0, 11.0) {
            seg.mouseDown(&e);
        }
        let by_mouse = seg.selected_segment();
        let r0 = seg.segment_rect(0).unwrap_or_default();
        if let Some(e) = mouse(NSEventType::LeftMouseDown, num, r0.origin.x + 5.0, 11.0) {
            seg.mouseDown(&e);
        }
        expect(
            &mut out,
            "segments_keys_and_mouse_hit_testing",
            path == [0, 1, 2, 2, 1] && by_mouse == 2 && seg.selected_segment() == 0,
            || format!("keys {path:?} mouse {by_mouse}"),
        );
        // Disabled: no key, mouse or accessibility press changes anything (no action is sent).
        seg.setEnabled(false);
        press(124);
        if let Some(e) = mouse(NSEventType::LeftMouseDown, num, r2.origin.x + 5.0, 11.0) {
            seg.mouseDown(&e);
        }
        // SAFETY: the control's own accessibility increment.
        let inc: bool = unsafe { msg_send![&*seg, accessibilityPerformIncrement] };
        let seg_still = seg.selected_segment() == 0 && !inc;

        // The switch: release inside toggles, a drag out cancels, AX press, disabled.
        let sw = super::widgets::Switch::new(mtm);
        sw.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(38.0, 22.0)));
        let swin = host(&sw, 38.0, 22.0);
        let snum = swin.windowNumber();
        let click = |x_up: f64| {
            if let Some(e) = mouse(NSEventType::LeftMouseDown, snum, 19.0, 11.0) {
                sw.mouseDown(&e);
            }
            if let Some(e) = mouse(NSEventType::LeftMouseUp, snum, x_up, 11.0) {
                sw.mouseUp(&e);
            }
            sw.state() == NSControlStateValueOn
        };
        let dragged_out = click(200.0);
        let released_inside = click(19.0);
        // SAFETY: the control's own accessibility press.
        let ax: bool = unsafe { msg_send![&*sw, accessibilityPerformPress] };
        let toggled_back = sw.state() == NSControlStateValueOff;
        sw.setEnabled(false);
        let (down_on, space_on) = (click(19.0), {
            if let Some(e) = key(49) {
                sw.keyDown(&e);
            }
            sw.state() == NSControlStateValueOn
        });
        // SAFETY: as above.
        let ax_off: bool = unsafe { msg_send![&*sw, accessibilityPerformPress] };
        expect(
            &mut out,
            "switch_mouse_up_and_disabled_state",
            !dragged_out
                && released_inside
                && ax
                && toggled_back
                && !down_on
                && !space_on
                && !ax_off
                && seg_still,
            || {
                format!(
                    "out {dragged_out} in {released_inside} ax {ax} back {toggled_back} disabled: click {down_on} space {space_on} ax {ax_off} seg {seg_still}"
                )
            },
        );

        // A 2x render has twice the pixels, with the same colours.
        let on2 = super::widgets::Switch::new(mtm);
        on2.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(38.0, 22.0)));
        on2.set_state(NSControlStateValueOn);
        let rep = bitmap(&on2, 2.0)?;
        let c: Option<Retained<NSColor>> = rep
            .colorAtX_y(12, 22)
            .and_then(|c| c.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()));
        let track = c.map(|c| {
            (
                (c.redComponent() * 255.0).round() as i32,
                (c.greenComponent() * 255.0).round() as i32,
            )
        });
        expect(
            &mut out,
            "switch_renders_at_2x",
            rep.pixelsWide() == 76
                && rep.pixelsHigh() == 44
                && track.is_some_and(|t| (t.0 - 0x8A).abs() <= 6 && (t.1 - 0x3C).abs() <= 6),
            || format!("{}x{} {track:?}", rep.pixelsWide(), rep.pixelsHigh()),
        );

        // The key loop: Tab (selectNextKeyView) lands on the switch.
        let loop_sw = super::widgets::Switch::new(mtm);
        loop_sw.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(38.0, 22.0)));
        let holder = NSView::initWithFrame(
            mtm.alloc(),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(38.0, 22.0)),
        );
        holder.addSubview(&loop_sw);
        let lwin = host(&holder, 38.0, 22.0);
        lwin.recalculateKeyViewLoop();
        let _ = lwin.makeFirstResponder(None);
        // Tab from the container: the next valid key view takes the keys.
        lwin.selectKeyViewFollowingView(&holder);
        let first = lwin.firstResponder();
        expect(
            &mut out,
            "tab_reaches_the_switch",
            first.is_some_and(|f| {
                std::ptr::eq(
                    (&raw const *f).cast::<u8>(),
                    (&raw const *loop_sw).cast::<u8>(),
                )
            }),
            || "the switch is not the first responder after selectNextKeyView".to_owned(),
        );
        drop((win, swin, lwin));
    }

    // Cmd+W: `performClose:` closes the window (it is kept for the next Cmd+,).
    let closed = Rc::new(Cell::new(false));
    let c2 = Rc::clone(&closed);
    let block = block2::RcBlock::new(
        move |_n: std::ptr::NonNull<objc2_foundation::NSNotification>| {
            c2.set(true);
        },
    );
    // SAFETY: AppKit's notification-name constant; the block only sets a flag, on this thread.
    let token = unsafe {
        objc2_foundation::NSNotificationCenter::defaultCenter()
            .addObserverForName_object_queue_usingBlock(
                Some(objc2_app_kit::NSWindowWillCloseNotification),
                Some(&*inner.window),
                None,
                &block,
            )
    };
    sw.perform_close();
    // SAFETY: the token `addObserverForName...` returned on this centre.
    unsafe {
        objc2_foundation::NSNotificationCenter::defaultCenter().removeObserver(AsRef::<
            objc2::runtime::AnyObject,
        >::as_ref(
            &*token
        ));
    }
    expect(
        &mut out,
        "perform_close_closes_the_window",
        closed.get(),
        || "no NSWindowWillCloseNotification".to_owned(),
    );

    // The window touched nothing but the config file (and left no temp file).
    let stray: Vec<String> = std::fs::read_dir(dir.join("main"))
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != "inkterm.toml")
        .collect();
    expect(&mut out, "no_stray_files", stray.is_empty(), || {
        format!("{stray:?}")
    });

    // Profile override: read-only with its note, never written.
    let spy2 = Rc::new(Spy::default());
    let text = "[profiles.default.font]\nsize = 15\n";
    let (sw2, path2) = rig(&dir.join("profile"), text, &spy2)?;
    let i2 = &sw2.inner;
    let (enabled, note) = match i2.row_ui_for("font.size") {
        Some(r) => (
            match &r.controls {
                Controls::Slider { slider, .. } => slider.isEnabled(),
                _ => true,
            },
            r.note.stringValue().to_string(),
        ),
        None => (true, String::new()),
    };
    if let Some(Controls::Slider { slider, .. }) = i2.row_ui_for("font.size").map(|r| &r.controls) {
        slider.setDoubleValue(20.0);
        fire(slider);
    }
    expect(
        &mut out,
        "profile_override_is_read_only",
        !enabled
            && note == "Set in [profiles.default]"
            && std::fs::read_to_string(&path2).unwrap_or_default() == text
            && spy2.reloads.get() == 0,
        || format!("enabled {enabled} note {note:?}"),
    );
    // A font family from the file that is not installed stays shown, marked.
    let spy3 = Rc::new(Spy::default());
    let (sw3, _) = rig(
        &dir.join("font"),
        "[font]\nfamily = \"No Such Family Inkterm\"\n",
        &spy3,
    )?;
    let shown = match sw3.inner.row_ui_for("font.family").map(|r| &r.controls) {
        Some(Controls::Select { popup, .. }) => popup
            .titleOfSelectedItem()
            .map(|t| t.to_string())
            .unwrap_or_default(),
        _ => String::new(),
    };
    expect(
        &mut out,
        "missing_font_family_stays_shown_and_marked",
        shown == "No Such Family Inkterm (not installed)",
        || shown.clone(),
    );
    Ok(out)
}

/// `inkterm --settings-selftest DIR` / `inkterm --render-settings DIR` (debug builds). `None`
/// for any other command line.
pub(crate) fn flag() -> Option<ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [flag, dir] = args.as_slice() else {
        return None;
    };
    let dir = Path::new(dir);
    match flag.as_str() {
        "--settings-selftest" => Some(match exercise(dir) {
            Ok(checks) => {
                let mut failed = 0;
                for (name, r) in &checks {
                    match r {
                        Ok(()) => println!("PASS {name}"),
                        Err(why) => {
                            failed += 1;
                            println!("FAIL {name}: {why}");
                        }
                    }
                }
                if failed == 0 {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                }
            }
            Err(e) => {
                eprintln!("inkterm: --settings-selftest: {e}");
                ExitCode::from(2)
            }
        }),
        "--audit-settings-selftest" => Some(match audit::exercise(dir) {
            Ok(checks) => {
                let mut failed = 0;
                for (name, r) in &checks {
                    match r {
                        Ok(()) => println!("PASS {name}"),
                        Err(why) => {
                            failed += 1;
                            println!("FAIL {name}: {why}");
                        }
                    }
                }
                ExitCode::from(u8::try_from(failed.min(100)).unwrap_or(100))
            }
            Err(e) => {
                eprintln!("inkterm: --audit-settings-selftest: {e}");
                ExitCode::from(101)
            }
        }),
        "--render-settings" => Some(match render_all(dir) {
            Ok(n) => {
                println!("wrote {n} PNGs to {}", dir.display());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("inkterm: --render-settings: {e}");
                ExitCode::from(1)
            }
        }),
        _ => None,
    }
}

/// A PNG of `view` at `scale` device pixels per point.
pub(super) fn png(view: &NSView, scale: f64) -> Result<Vec<u8>, String> {
    let rep = bitmap(view, scale)?;
    // SAFETY: an empty property dictionary is valid for PNG output.
    let data = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }
    .ok_or("PNG encoding failed")?;
    Ok(data.to_vec())
}

/// `view` drawn offscreen into a bitmap at `scale` device pixels per point.
fn bitmap(view: &NSView, scale: f64) -> Result<objc2::rc::Retained<NSBitmapImageRep>, String> {
    use objc2::AnyThread as _;
    let bounds = view.bounds();
    let (w, h) = (
        (bounds.size.width * scale).round() as isize,
        (bounds.size.height * scale).round() as isize,
    );
    // SAFETY: a fresh bitmap of w x h pixels, 8 bits, 4 samples, RGB with alpha; the planes
    // and the row size are allocated by AppKit (null and 0).
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            w,
            h,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )
    }
    .ok_or("no bitmap")?;
    // The size in points: the bitmap is `scale` times denser than the view.
    rep.setSize(bounds.size);
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    Ok(rep)
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(dir.join(name), bytes).map_err(|e| format!("{name}: {e}"))
}

/// The window's content at 1x and 2x, and (for a long section) the whole document.
fn capture(sw: &SettingsWindow, dir: &Path, stem: &str, full: bool) -> Result<usize, String> {
    // Closest to the active look an offscreen window can have: ask for key status (AppKit
    // grants it only to a window that is on screen, which a capture never is).
    sw.inner.window.makeKeyWindow();
    if !KEY_NOTED.replace(true) {
        eprintln!("capture: window is key = {}", sw.inner.window.isKeyWindow());
    }
    let content = sw.inner.ui().content.clone();
    content.layoutSubtreeIfNeeded();
    write(dir, &format!("{stem}.png"), &png(&content, 1.0)?)?;
    write(dir, &format!("{stem}@2x.png"), &png(&content, 2.0)?)?;
    let mut n = 2;
    if full && let Some(doc) = sw.inner.ui().scroll.documentView() {
        write(dir, &format!("{stem}_full.png"), &png(&doc, 1.0)?)?;
        n += 1;
    }
    Ok(n)
}

fn render_all(dir: &Path) -> Result<usize, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let scratch = std::env::temp_dir().join(format!("ik-render-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let spy = Rc::new(Spy::default());
    let mut n = 0;
    // The seven sections, on a config that has a profile and the hotkey window on.
    let base = "[general]\ndefault_profile = \"work\"\n[profiles.work.font]\nsize = 15\n[font]\nsize = 14\n[sound]\nenabled = true\n[hotkey_window]\nenabled = true\nkey = \"ctrl+grave\"\n";
    let (sw, _) = rig(&scratch.join("sections"), base, &spy)?;
    for (i, s) in Section::ALL.iter().enumerate() {
        sw.select(*s);
        let stem = format!(
            "{:02}_{}",
            i + 1,
            s.title().to_lowercase().replace(' ', "_")
        );
        n += capture(&sw, dir, &stem, true)?;
    }
    // A dimmed section: the lamp switched off.
    let (sw, _) = rig(&scratch.join("dimmed"), "[lamp]\nenabled = false\n", &spy)?;
    sw.select(Section::Lamp);
    n += capture(&sw, dir, "08_dimmed_lamp_off", false)?;
    // Schema error (case b): the bad row shows its diagnostic, everything else is off.
    let (sw, _) = rig(
        &scratch.join("schema"),
        "[lamp]\nbrightness = \"loud\"\n",
        &spy,
    )?;
    sw.select(Section::Lamp);
    n += capture(&sw, dir, "09_schema_error", false)?;
    // Syntax error (case a): the banner with the diagnostic and Open config file.
    let (sw, _) = rig(&scratch.join("syntax"), "[lamp\nbrightness = \n", &spy)?;
    n += capture(&sw, dir, "10_syntax_error_banner", false)?;
    // An error after a write: the banner with Revert.
    let (sw, _) = rig(&scratch.join("revert"), "[bell]\nvisual = true\n", &spy)?;
    sw.inner.commit(
        &inkterm_config::store::Change::set(
            "lamp.model",
            inkterm_config::schema::Val::Str("sideways".into()),
        ),
        None,
    );
    n += capture(&sw, dir, "11_error_after_write_banner", false)?;
    // A read-only file: the banner with the reason.
    let (sw, path) = rig(&scratch.join("readonly"), "[bell]\nvisual = true\n", &spy)?;
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400));
    }
    sw.inner.refresh(&Config::default(), Notes::default());
    n += capture(&sw, dir, "12_read_only_banner", false)?;
    // The kitty confirmation sheet's content.
    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    let alert = super::kitty_alert(mtm);
    alert.layout();
    let view = alert
        .window()
        .contentView()
        .ok_or("the alert has no content view")?;
    write(dir, "13_kitty_confirm_sheet.png", &png(&view, 1.0)?)?;
    write(dir, "13_kitty_confirm_sheet@2x.png", &png(&view, 2.0)?)?;
    // AppKit does not draw an alert's text into a window that is not on screen (the D121
    // render has the same limit), so the texts and buttons go in a sidecar file.
    let mut text = format!(
        "message: {}\ninformative text: {}\n",
        alert.messageText(),
        alert.informativeText()
    );
    let _ = alert.window();
    for b in &alert.buttons() {
        let _ = writeln!(
            text,
            "button {:?}: default (Return) = {}",
            b.title().to_string(),
            b.keyEquivalent().to_string() == "\r"
        );
    }
    write(dir, "13_kitty_confirm_sheet.txt", text.as_bytes())?;
    n += 3;
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(n)
}
