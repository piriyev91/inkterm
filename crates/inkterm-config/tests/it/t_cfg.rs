//! T-CFG (SPEC 10): profile resolution, last-good-config retention and live reload through a
//! real file-system watcher in a temporary directory.
#![allow(clippy::float_cmp, reason = "values parsed from exact literals")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers: a failure is the test failing"
)]

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use inkterm_config::schema::{FontWeight, InkStyle, LampModel, Theme};
use inkterm_config::{
    Config, ConfigWatcher, LiveConfig, LoadResult, UnknownProfile, create_default_file,
    load_or_default, parse,
};

const PROFILES: &str = r#"
[general]
default_profile = "work"

[font]
size = 14

[profiles.default]
env = { EDITOR = "vim", LANG = "en_US.UTF-8" }
cwd = "~"
[profiles.default.ink]
style = "seasoned"

[profiles.work]
command = ["/bin/zsh", "-l"]
cwd = "~/src"
env = { EDITOR = "nvim" }
[profiles.work.font]
size = 17
weight = "bold"
[profiles.work.lamp]
model = "fan"
brightness = 9.0
[profiles.work.lamp.bottom]
half_angle = 60
[profiles.work.appearance]
theme = "daylight"
[profiles.work.scrollback]
lines = 500
[profiles.work.window]
columns = 80
"#;

#[test]
fn profile_resolution() {
    let loaded = parse(PROFILES, None).expect("rejected");
    // Clamped brightness and the per-profile [window] table are warnings.
    let w: Vec<_> = loaded.warnings.iter().map(|d| d.line).collect();
    assert_eq!(w, [23, 30], "{:?}", loaded.warnings);
    let c = &loaded.config;
    assert_eq!(c.profile_names(), ["default", "work"]);

    // `None` = general.default_profile = work, over default, over the base.
    let r = c.resolve(None).unwrap();
    assert_eq!(r.profile, "work");
    assert_eq!(r.config.font.size, 17.0);
    assert_eq!(r.config.font.weight, FontWeight::Bold);
    assert_eq!(r.config.ink.style, InkStyle::Seasoned);
    assert_eq!(r.config.lamp.model, LampModel::Fan);
    assert_eq!(r.config.lamp.brightness, 1.6);
    assert_eq!(r.config.lamp.bottom.half_angle, 60.0);
    assert_eq!(r.config.appearance.theme, Theme::Daylight);
    assert_eq!(r.config.scrollback.lines, 500);
    assert_eq!(r.config.window.columns, 100, "[window] is not per profile");
    assert_eq!(
        r.command.as_deref(),
        Some(&["/bin/zsh".into(), "-l".into()][..])
    );
    assert_eq!(r.cwd.as_deref(), Some("~/src"));
    assert_eq!(r.env.get("EDITOR").map(String::as_str), Some("nvim"));
    assert_eq!(r.env.get("LANG").map(String::as_str), Some("en_US.UTF-8"));

    // The default profile alone.
    let r = c.resolve(Some("default")).unwrap();
    assert_eq!(r.config.font.size, 14.0);
    assert_eq!(r.config.ink.style, InkStyle::Seasoned);
    assert_eq!(r.config.lamp.model, LampModel::Bottom);
    assert_eq!(r.command, None);
    assert_eq!(r.cwd.as_deref(), Some("~"));

    assert_eq!(c.resolve(Some("nope")), Err(UnknownProfile("nope".into())));

    // Without any profile table, `default` exists and changes nothing.
    let base = Config::default();
    let r = base.resolve(None).unwrap();
    assert_eq!(r.profile, "default");
    assert_eq!(r.config, base);
}

#[test]
fn invalid_file_keeps_last_good() {
    let mut live = LiveConfig::new(parse("[font]\nsize = 18\n", None));
    assert_eq!(live.config().font.size, 18.0);
    assert!(live.banner().is_empty());

    // A wrong type rejects the whole file: nothing of it applies, the banner shows the error.
    let changed = live.apply(parse("[font]\nsize = 20\nweight = 3\n", None));
    assert!(!changed);
    assert_eq!(live.config().font.size, 18.0);
    assert_eq!(live.banner().len(), 1);
    assert_eq!(live.banner()[0].line, 3);

    // A good file applies and clears the banner; warnings show without rejecting it.
    assert!(live.apply(parse("[font]\nsize = 20\nwat = 1\n", None)));
    assert_eq!(live.config().font.size, 20.0);
    assert_eq!(live.banner().len(), 1);
    assert!(!live.banner()[0].is_error());
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("inkterm-config-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn next(rx: &mpsc::Receiver<LoadResult>) -> LoadResult {
    rx.recv_timeout(Duration::from_secs(10))
        .expect("no reload within 10 s")
}

fn assert_quiet(rx: &mpsc::Receiver<LoadResult>) {
    if let Ok(r) = rx.recv_timeout(Duration::from_millis(800)) {
        panic!("unexpected reload: {r:?}");
    }
}

#[test]
fn reload_through_the_watcher() {
    let dir = temp_dir("reload");
    let path = dir.join("inkterm.toml");
    std::fs::write(&path, "[font]\nsize = 16\n").unwrap();
    let mut live = LiveConfig::new(load_or_default(&path));
    assert_eq!(live.config().font.size, 16.0);

    let (tx, rx) = mpsc::channel();
    let watcher = ConfigWatcher::spawn(path.clone(), move |r| {
        let _ = tx.send(r);
    })
    .unwrap();

    // Plain write.
    std::fs::write(&path, "[font]\nsize = 17\n").unwrap();
    assert!(live.apply(next(&rx)));
    assert_eq!(live.config().font.size, 17.0);

    // Invalid content: delivered as errors, the last good config stays.
    std::fs::write(&path, "[font]\nsize = \"x\"\n").unwrap();
    assert!(!live.apply(next(&rx)));
    assert_eq!(live.config().font.size, 17.0);
    assert!(live.banner()[0].is_error());
    assert_eq!(live.banner()[0].file.as_deref(), Some(path.as_path()));

    // Editor-style atomic save: write a temporary file, rename it over the original.
    let tmp = dir.join(".inkterm.toml.swp");
    std::fs::write(&tmp, "[font]\nsize = 19\n").unwrap();
    std::fs::rename(&tmp, &path).unwrap();
    assert!(live.apply(next(&rx)));
    assert_eq!(live.config().font.size, 19.0);
    assert!(live.banner().is_empty());

    // A burst of saves within the debounce window gives one reload with the final content.
    for size in 20..25 {
        std::fs::write(&path, format!("[font]\nsize = {size}\n")).unwrap();
    }
    assert!(live.apply(next(&rx)));
    assert_eq!(live.config().font.size, 24.0);
    assert_quiet(&rx);

    // Same content again and unrelated files: nothing delivered.
    std::fs::write(&path, "[font]\nsize = 24\n").unwrap();
    std::fs::write(dir.join("other.txt"), "x").unwrap();
    assert_quiet(&rx);

    // Deleting the file keeps the current configuration.
    std::fs::remove_file(&path).unwrap();
    assert_quiet(&rx);

    drop(watcher);
    let _ = std::fs::remove_dir_all(&dir);
}

/// FR-SET-4: the window's own write is noted, so the watcher skips its event (the file is loaded
/// once per write); an outside write still arrives.
#[test]
fn set_live_reload_once_watcher_skips_own_write() {
    use inkterm_config::schema::Val;
    use inkterm_config::store::{self, Change, Policy};
    use std::os::unix::fs::MetadataExt as _;
    let dir = temp_dir("note");
    let path = dir.join("inkterm.toml");
    std::fs::write(&path, "[font]\nsize = 16\n").unwrap();
    let (tx, rx) = mpsc::channel();
    let watcher = ConfigWatcher::spawn(path.clone(), move |r| {
        let _ = tx.send(r);
    })
    .unwrap();
    let policy = Policy {
        uid: std::fs::metadata(&dir).unwrap().uid(),
    };
    // Without a note the write is delivered once, after the debounce.
    store::save(
        &path,
        &Change::set("font.size", Val::Float(17.0)),
        None,
        policy,
        &mut store::Real,
    )
    .unwrap();
    assert_eq!(next(&rx).unwrap().config.font.size, 17.0);
    // With the note (as the window does right after its write) nothing is delivered.
    let saved = store::save(
        &path,
        &Change::set("font.size", Val::Float(18.0)),
        None,
        policy,
        &mut store::Real,
    )
    .unwrap();
    watcher.note_written(saved.new.as_bytes());
    assert_quiet(&rx);
    // An outside edit still arrives.
    std::fs::write(&path, "[font]\nsize = 20\n").unwrap();
    assert_eq!(next(&rx).unwrap().config.font.size, 20.0);
    drop(watcher);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_created_later_in_a_missing_directory() {
    let dir = temp_dir("later");
    let path = dir.join("a").join("inkterm").join("inkterm.toml");
    let (tx, rx) = mpsc::channel();
    let _watcher = ConfigWatcher::spawn(path.clone(), move |r| {
        let _ = tx.send(r);
    })
    .unwrap();
    assert!(create_default_file(&path).unwrap());
    assert!(!create_default_file(&path).unwrap(), "never overwrites");
    let loaded = next(&rx).expect("default file rejected");
    assert_eq!(loaded.config, Config::default());

    std::fs::write(&path, "[ink]\nstyle = \"clean\"\n").unwrap();
    let loaded = next(&rx).expect("rejected");
    assert_eq!(loaded.config.ink.style, InkStyle::Clean);
    let _ = std::fs::remove_dir_all(&dir);
}
