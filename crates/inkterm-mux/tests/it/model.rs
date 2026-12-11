//! T-SS-MODEL and T-SS-STATE (WP-SS4): the model document, tombstones, pane facts and status,
//! freeze and the state file, with the server in this process on real PTYs.
// Test code: a failed expectation is the failure (`clippy.toml` exempts unit tests only).
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;
use std::time::Duration;

use crate::common::*;
use inkterm_mux_proto::{Control, ModelSnapshot, PaneEventKind};
use serde_json::{Value, json};

fn get(ctl: &mut Ctl) -> ModelSnapshot {
    match ctl.request(|id| Control::ModelGet { id }) {
        Control::Ok { data, .. } => serde_json::from_value(data).expect("snapshot"),
        other => panic!("Model.Get failed: {other:?}"),
    }
}

fn put(ctl: &mut Ctl, rev: u64, doc: Value) -> Control {
    ctl.request(|id| Control::ModelPut { id, rev, doc })
}

/// A one-window document whose tabs are single panes with these keys.
fn doc(keys: &[u64]) -> Value {
    let tabs: Vec<Value> = keys
        .iter()
        .map(|k| json!({ "layout": { "type": "pane", "key": k } }))
        .collect();
    json!({ "version": 1, "windows": [{ "tabs": tabs }] })
}

fn facts(snap: &ModelSnapshot, key: u64) -> Option<&inkterm_mux_proto::Facts> {
    snap.facts.iter().find(|f| f.key == key).map(|f| &f.facts)
}

fn file(dir: &Path) -> Option<Value> {
    std::fs::read(dir.join("session.json"))
        .ok()
        .map(|b| serde_json::from_slice(&b).expect("state file json"))
}

#[test]
fn put_needs_the_current_revision_and_get_returns_the_document() {
    let td = TestDir::new();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let snap = get(&mut ctl);
    assert_eq!(snap.rev, 0);
    assert_eq!(snap.doc, json!({ "version": 1, "windows": [] }));
    assert!(matches!(put(&mut ctl, 0, doc(&[])), Control::Ok { data, .. } if data["rev"] == 1));
    assert!(matches!(put(&mut ctl, 0, doc(&[])), Control::Err { code, .. } if code == "stale_rev"));
    assert!(
        matches!(put(&mut ctl, 1, json!({ "version": 7 })), Control::Err { code, .. } if code == "bad_request")
    );
    assert_eq!(get(&mut ctl).rev, 1);
}

/// AC-2.5 (server side): a pane killed, or one that exits by itself, is tombstoned; facts report
/// it ended; a document that drops the key prunes the tombstone (D-SS-53).
#[test]
fn ended_panes_are_tombstoned_until_the_document_drops_them() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let exits = ctl.spawn(sh("exit 3", &work), 80, 24);
    let killed = ctl.spawn(shell(&work), 80, 24);
    ctl.wait_event(|e| matches!(e, PaneEventKind::Exit { .. }));
    assert!(matches!(
        put(&mut ctl, 0, doc(&[exits, killed])),
        Control::Ok { .. }
    ));
    assert!(matches!(
        ctl.request(|id| Control::PaneKill {
            id,
            keys: vec![killed]
        }),
        Control::Ok { .. }
    ));
    let snap = get(&mut ctl);
    let e = facts(&snap, exits).expect("exited pane is held");
    assert_eq!(e.alive, Some(false));
    assert_eq!(e.exit_status.and_then(|s| s.code), Some(3));
    let k = facts(&snap, killed).expect("killed pane is tombstoned");
    assert_eq!(k.alive, Some(false));
    assert_eq!(k.exit_status.and_then(|s| s.signal), Some(libc::SIGHUP));
    // The GUI drops the killed row: its tombstone goes, the held pane stays reported.
    assert!(matches!(
        put(&mut ctl, 1, doc(&[exits])),
        Control::Ok { .. }
    ));
    let snap = get(&mut ctl);
    assert!(facts(&snap, killed).is_none());
    assert!(facts(&snap, exits).is_some());
}

/// D-SS-11: the server's status of every pane (running, result, unseen output) is reported in
/// the facts, and `Pane.Seen` clears the unseen flags and re-arms the edge-triggered `Output`.
#[test]
fn status_follows_events_and_pane_seen_clears_unseen_output() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let key = ctl.spawn(sh("printf 'hi\\n'; read _", &work), 80, 24);
    ctl.wait_event(|e| matches!(e, PaneEventKind::Output));
    let status = |ctl: &mut Ctl| facts(&get(ctl), key).expect("facts").status.clone();
    assert_eq!(status(&mut ctl), Some(json!({ "output_unseen": true })));
    assert!(matches!(
        ctl.request(|id| Control::PaneSeen { id, key }),
        Control::Ok { .. }
    ));
    assert_eq!(status(&mut ctl), Some(json!({})));
    assert!(matches!(
        ctl.request(|id| Control::PaneSeen { id, key: 999 }),
        Control::Err { code, .. } if code == "no_such_pane"
    ));
    // Re-armed: new output reports again.
    let mut d = DataClient::subscribe(h.socket_path(), key, 80, 24);
    d.input("\n");
    ctl.wait_event(|e| matches!(e, PaneEventKind::Output));
}

/// T-SS-STATE: the document reaches the server's own file within the debounce, with each row's
/// folder overlaid by key, the next key and the tombstones; a new server loads it as a cold
/// model and continues the keys (D-SS-31, D-SS-34, D-SS-35).
#[test]
fn the_state_file_is_written_debounced_and_a_new_server_loads_it_cold() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc_state(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let live = ctl.spawn(shell(&work), 80, 24);
    let gone = ctl.spawn(sh("exit 0", &work), 80, 24);
    ctl.wait_event(|e| matches!(e, PaneEventKind::Exit { .. }));
    assert!(matches!(
        put(&mut ctl, 0, doc(&[live, gone])),
        Control::Ok { .. }
    ));
    assert!(
        wait_for(Duration::from_secs(5), || file(td.path()).is_some_and(
            |f| f["windows"][0]["tabs"]
                .as_array()
                .is_some_and(|t| t.len() == 2)
        )),
        "the state file was not written"
    );
    let f = file(td.path()).unwrap();
    assert_eq!(
        f["windows"][0]["tabs"][0]["layout"]["cwd"],
        json!(work.to_string_lossy())
    );
    assert_eq!(f["mux"]["next_key"], json!(gone + 1));
    assert_eq!(f["mux"]["tombstones"][0]["key"], json!(gone));
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &std::fs::metadata(td.path().join("session.json"))
            .unwrap()
            .permissions(),
    );
    assert_eq!(mode & 0o777, 0o600);
    drop(ctl);
    h.shutdown();
    let _ = h.wait();

    // A reboot: the new server has no live pane; rows are cold except the tombstoned one.
    let h = start_inproc_state(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let snap = get(&mut ctl);
    assert_eq!(snap.rev, 0);
    assert_eq!(
        snap.doc["windows"][0]["tabs"].as_array().map(Vec::len),
        Some(2)
    );
    assert!(facts(&snap, live).is_none(), "a cold row has no facts");
    assert_eq!(facts(&snap, gone).and_then(|f| f.alive), Some(false));
    // A cold row restarts under its own key; a new pane gets a key above every old one.
    let reply = ctl.request(|id| Control::PaneSpawn {
        id,
        key: Some(live),
        options: shell(&work),
        env: inkterm_mux_proto::Env::default(),
        config: Value::Null,
        size: inkterm_mux_proto::Size { cols: 80, rows: 24 },
        resume: None,
    });
    assert!(matches!(reply, Control::Ok { data, .. } if data["key"] == live));
    assert!(ctl.spawn(shell(&work), 80, 24) > gone);
}

/// D-SS-45: after `Server.Freeze` nothing is persisted (a later `Model.Put` or exit leaves the
/// file as frozen); a GUI attaching again lifts the freeze.
#[test]
fn a_freeze_writes_once_and_then_persists_nothing_until_a_gui_attaches() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc_state(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let key = ctl.spawn(shell(&work), 80, 24);
    assert!(matches!(put(&mut ctl, 0, doc(&[key])), Control::Ok { .. }));
    assert!(matches!(
        ctl.request(|id| Control::ServerFreeze { id }),
        Control::Ok { .. }
    ));
    let frozen = std::fs::read(td.path().join("session.json")).expect("written at the freeze");
    assert!(matches!(put(&mut ctl, 1, doc(&[])), Control::Ok { .. }));
    assert!(matches!(
        ctl.request(|id| Control::PaneKill {
            id,
            keys: vec![key]
        }),
        Control::Ok { .. }
    ));
    std::thread::sleep(Duration::from_millis(1500));
    h.write_state();
    assert_eq!(
        std::fs::read(td.path().join("session.json")).unwrap(),
        frozen
    );
    // A new GUI (a cancelled logout) lifts the freeze.
    let mut again = Ctl::gui(h.socket_path());
    assert!(matches!(put(&mut again, 2, doc(&[])), Control::Ok { .. }));
    assert!(wait_for(Duration::from_secs(5), || {
        std::fs::read(td.path().join("session.json")).is_ok_and(|b| b != frozen)
    }));
}

fn procs(ctl: &mut Ctl, keys: Vec<u64>) -> Vec<Value> {
    match ctl.request(|id| Control::PaneProcs { id, keys }) {
        Control::Ok { data, .. } => data["procs"].as_array().cloned().unwrap_or_default(),
        other => panic!("Pane.Procs failed: {other:?}"),
    }
}

/// `Pane.Procs` (WP-SS7): the program in the foreground of a pane's PTY, `null` for an idle
/// shell; an unknown key is left out.
#[test]
fn pane_procs_names_the_foreground_program_of_each_pane() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let busy = ctl.spawn(shell(&work), 80, 24);
    let idle = ctl.spawn(shell(&work), 80, 24);
    let mut data = DataClient::subscribe(h.socket_path(), busy, 80, 24);
    data.input("sleep 600\n");
    let mut seen = Vec::new();
    assert!(
        wait_for(patience(), || {
            seen = procs(&mut ctl, vec![busy, idle, 999]);
            seen.len() == 2 && seen[0]["foreground"] == json!("sleep")
        }),
        "{seen:?}"
    );
    assert_eq!(seen[0]["key"], json!(busy));
    assert_eq!(seen[1], json!({ "key": idle, "foreground": null }));
}

/// `Server.Shutdown { end_sessions: true }` (D-SS-42, AC-9.4 server side): the reply comes,
/// the state is written with `mux.ended` and without tombstones for the panes it hung up, no
/// pane process stays and the server stops.
#[test]
fn a_shutdown_ends_every_pane_writes_ended_and_stops() {
    let td = TestDir::new();
    let work = td.scratch();
    let h = start_inproc_state(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let a = ctl.spawn(shell(&work), 80, 24);
    let b = ctl.spawn(sh("sleep 600", &work), 80, 24);
    assert!(matches!(put(&mut ctl, 0, doc(&[a, b])), Control::Ok { .. }));
    let pids: Vec<u32> = [a, b]
        .iter()
        .map(|k| h.pane(*k).unwrap().terminal().child_pid().unwrap())
        .collect();
    assert!(matches!(
        ctl.request(|id| Control::ServerShutdown {
            id,
            end_sessions: true
        }),
        Control::Ok { .. }
    ));
    assert_eq!(h.wait(), inkterm_mux::server::StopReason::Requested);
    let file: Value =
        serde_json::from_slice(&std::fs::read(td.path().join("session.json")).unwrap()).unwrap();
    assert_eq!(file["mux"]["ended"], json!(true), "{file}");
    assert!(
        file["mux"]["tombstones"]
            .as_array()
            .is_none_or(Vec::is_empty),
        "{file}"
    );
    for pid in pids {
        assert!(
            wait_for(patience(), || {
                // SAFETY: signal 0 only checks that the process exists.
                unsafe { libc::kill(i32::try_from(pid).unwrap(), 0) != 0 }
            }),
            "pid {pid} still runs"
        );
    }
}

/// AC-6.2 (D-SS-32): a state file of a newer version is kept as `session.json.v99.bak`, byte
/// for byte, and the server writes a fresh state of its own version.
#[test]
fn a_newer_version_file_is_kept_as_bak_and_a_fresh_state_is_written() {
    let td = TestDir::new();
    let work = td.scratch();
    let newer = br#"{"version":99,"windows":[{"future":true}]}"#;
    std::fs::write(td.path().join("session.json"), newer).unwrap();
    let h = start_inproc_state(td.path());
    let mut ctl = Ctl::gui(h.socket_path());
    let snap = get(&mut ctl);
    assert_eq!(
        snap.doc["windows"].as_array().map_or(0, Vec::len),
        0,
        "the newer file was loaded: {}",
        snap.doc
    );
    let a = ctl.spawn(shell(&work), 80, 24);
    assert!(matches!(
        put(&mut ctl, snap.rev, doc(&[a])),
        Control::Ok { .. }
    ));
    assert!(
        wait_for(Duration::from_secs(5), || file(td.path())
            .is_some_and(|f| f["version"] == json!(1))),
        "no fresh state file"
    );
    assert_eq!(
        std::fs::read(td.path().join("session.json.v99.bak")).unwrap(),
        newer
    );
}
