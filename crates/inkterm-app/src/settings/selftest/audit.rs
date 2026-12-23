//! Functional audit A (Settings), the real window offscreen: `inkterm --audit-settings-selftest
//! DIR` (debug builds). Prints `PASS name` / `FAIL name: why` like `--settings-selftest`, on a
//! config file in `DIR` only. Run by `tests/audit_e2e_settings.rs`.
//!
//! A `FAIL` of a `bug_a0NN_...` check is a known bug of the audit document
//! (`docs/audit/2026-11-functional-audit-A-settings.md`); the check asserts the correct behaviour.

use std::path::Path;
use std::rc::Rc;

use inkterm_config::rows;
use inkterm_config::schema::Val;
use objc2_app_kit::{NSAccessibility as _, NSControlStateValueOn, NSView};

use super::{Check, Spy, expect, fire, label_of, rig, row_index};
use crate::settings::build::Controls;
use crate::settings::logic;

fn help_of(v: &NSView) -> String {
    v.accessibilityHelp()
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn alpha_of(ui: &crate::settings::build::RowUi) -> f64 {
    ui.root.alphaValue()
}

fn enabled(c: &Controls) -> bool {
    match c {
        Controls::Toggle(c) => c.isEnabled(),
        Controls::Segmented(c) => c.isEnabled(),
        Controls::Slider { slider, .. } => slider.isEnabled(),
        Controls::Number { field, .. } | Controls::Text(field) => field.isEnabled(),
        Controls::Select { popup, .. } => popup.isEnabled(),
        Controls::Colour(c) => c.isEnabled(),
        Controls::Shortcut(c) | Controls::Button(c) => c.isEnabled(),
        Controls::Swatches { .. } => true,
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "one scenario, in the order a user does it"
)]
pub(super) fn exercise(dir: &Path) -> Result<Vec<Check>, String> {
    let spy = Rc::new(Spy::default());
    let mut out = Vec::new();
    let (sw, path) = rig(&dir.join("audit"), "[lamp]\nenabled = true\n", &spy)?;
    let inner = &sw.inner;
    let read = || std::fs::read_to_string(&path).unwrap_or_default();
    let colour_row = row_index("paper.color");
    let ui = |key: &str| inner.row_ui_for(key).ok_or_else(|| format!("no row {key}"));

    // Every row of the table has a control (rows that exist in this build).
    let present = rows::ROWS.iter().filter(|r| r.present()).count();
    let built = inner.ui().rows.iter().flatten().count();
    expect(
        &mut out,
        "every_present_row_is_built",
        built == present,
        || format!("{built} built, {present} present"),
    );

    // Paper scheme: the colour row names paper.color.
    {
        let r = ui("paper.color")?;
        expect(
            &mut out,
            "colour_row_paper_texts",
            r.name.stringValue().to_string() == "Paper colour"
                && r.key_line
                    .as_ref()
                    .map(|k| k.stringValue().to_string())
                    .as_deref()
                    == Some("paper.color"),
            || "name or key line wrong in the paper scheme".to_owned(),
        );
    }

    // Switch to the night scheme through the real menu (Paper, Night, then the themes).
    if let Controls::Select { popup, .. } = &ui("appearance.scheme")?.controls {
        popup.selectItemAtIndex(1);
        fire(popup);
    }
    expect(
        &mut out,
        "scheme_night_is_written",
        read().contains("scheme = \"night\""),
        read,
    );
    let r = ui("paper.color")?;
    let hint = r
        .hint
        .as_ref()
        .map(|h| h.stringValue().to_string())
        .unwrap_or_default();
    expect(
        &mut out,
        "night_colour_row_visible_texts_follow_the_scheme",
        r.name.stringValue().to_string() == "Night paper"
            && r.key_line
                .as_ref()
                .map(|k| k.stringValue().to_string())
                .as_deref()
                == Some("paper.night_color")
            && hint == rows::NIGHT_HINT,
        || format!("name {:?} hint {hint:?}", r.name.stringValue().to_string()),
    );
    // The accessibility label and help of the control (what VoiceOver reads) follow the scheme.
    if let Controls::Colour(w) = &r.controls {
        let (label, help) = (label_of(w), help_of(w));
        expect(
            &mut out,
            "bug_a013_colour_well_accessibility_label_follows_the_scheme",
            label == "Night paper",
            || format!("label {label:?}"),
        );
        expect(
            &mut out,
            "bug_a013_colour_well_accessibility_help_follows_the_scheme",
            help.contains("paper.night_color") && !help.contains("Sheet colour"),
            || format!("help {help:?}"),
        );
    }
    // The Default button is for the active key: nothing set yet, so it is off.
    expect(
        &mut out,
        "night_default_button_off_while_night_key_unset",
        r.default_button.as_ref().is_some_and(|b| !b.isEnabled()),
        || "enabled".to_owned(),
    );

    // The colour well writes the night key, not the paper key.
    inner.drag(colour_row, Val::Str("#505050".to_owned()), true);
    let text = read();
    expect(
        &mut out,
        "night_colour_is_written_to_night_color",
        text.contains("night_color = \"#505050\"") && !text.contains("\ncolor ="),
        || text.clone(),
    );
    let r = ui("paper.color")?;
    expect(
        &mut out,
        "night_default_button_on_after_write_and_removes_only_night_color",
        r.default_button.as_ref().is_some_and(|b| b.isEnabled()) && {
            if let Some(d) = &r.default_button {
                fire(d);
            }
            !read().contains("night_color")
        },
        read,
    );

    // Daylight dims the scheme row and the lamp rows (the lamp is off by default there).
    if let Controls::Segmented(c) = &ui("appearance.theme")?.controls {
        c.set_selected_segment(1);
        fire(c);
    }
    // `lamp.enabled = true` is in the file: lamp rows stay live, the scheme row dims.
    let scheme = ui("appearance.scheme")?;
    expect(
        &mut out,
        "daylight_dims_and_disables_the_scheme_row",
        !enabled(&scheme.controls)
            && (alpha_of(scheme) - logic::palette::DIMMED_ALPHA).abs() < 1e-6,
        || {
            format!(
                "enabled {} alpha {}",
                enabled(&scheme.controls),
                alpha_of(scheme)
            )
        },
    );
    // Remove lamp.enabled: daylight turns the lamp rows off.
    if let Some(d) = &ui("lamp.enabled")?.default_button {
        fire(d);
    }
    let lamp = ui("lamp.brightness")?;
    expect(
        &mut out,
        "daylight_without_lamp_dims_the_lamp_rows",
        !enabled(&lamp.controls) && (alpha_of(lamp) - logic::palette::DIMMED_ALPHA).abs() < 1e-6,
        || {
            format!(
                "enabled {} alpha {}",
                enabled(&lamp.controls),
                alpha_of(lamp)
            )
        },
    );
    // A dimmed row cannot be changed by its control (the toggle of a dependent switch).
    if let Controls::Toggle(c) = &ui("lamp.enabled")?.controls {
        c.set_state(NSControlStateValueOn);
        fire(c);
    }
    expect(
        &mut out,
        "lamp_switch_turns_the_lamp_rows_on_in_daylight",
        // A-018 (D-FIX-09): Daylight forces the brightness, so the row stays dimmed.
        !enabled(&ui("lamp.brightness")?.controls),
        read,
    );

    // Restart-only keys say so: the Font row of a live window only changes for new windows
    // (D-FIX-05, `Win::apply_options`).
    let font = ui("font.family")?;
    let hint = font
        .hint
        .as_ref()
        .map(|h| h.stringValue().to_string())
        .unwrap_or_default();
    expect(
        &mut out,
        "bug_a014_font_family_row_says_it_needs_a_restart",
        hint == "Applies to new windows",
        || format!("hint {hint:?}"),
    );

    // Tooltips: no row control carries one (a11y help only).
    let with_tip = inner
        .ui()
        .rows
        .iter()
        .flatten()
        .filter(|r| match &r.controls {
            Controls::Toggle(c) => c.toolTip().is_some(),
            Controls::Segmented(c) => c.toolTip().is_some(),
            Controls::Slider { slider, .. } => slider.toolTip().is_some(),
            Controls::Colour(c) => c.toolTip().is_some(),
            _ => false,
        })
        .count();
    out.push((
        "observation_row_controls_with_tooltips".to_owned(),
        if with_tip == 0 {
            Ok(())
        } else {
            Err(format!("{with_tip} controls have a tooltip"))
        },
    ));
    Ok(out)
}
