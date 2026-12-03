//! Dependency-rule test over `cargo metadata` (refactor step 0, part D; see
//! `docs/specs/refactor-step0.md` section 5 and `ARCHITECTURE.md`).
//!
//! The graph is read for both shipped Apple targets with all features. Only normal and build
//! edges count; dev edges never ship. A change that adds a crate or a cross-crate edge updates
//! the rule table here in the same commit.
//!
//! Test hook: `INKTERM_ARCH_METADATA=<file>` makes the test read that one metadata JSON file
//! instead of running `cargo metadata` (used only for negative checks).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::process::Command;

/// Kind of a dependency edge.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Normal,
    Build,
    Dev,
}

impl Kind {
    fn ships(self) -> bool {
        !matches!(self, Kind::Dev)
    }
}

/// package name -> list of (dependency name, kinds of that edge).
#[derive(Default, Debug)]
struct Graph {
    nodes: BTreeMap<String, Vec<(String, Vec<Kind>)>>,
    /// Workspace member names (from `workspace_members` of the metadata).
    members: BTreeSet<String>,
}

impl Graph {
    fn add(&mut self, from: &str, to: &str, kinds: &[Kind]) {
        self.nodes.entry(to.to_string()).or_default();
        self.nodes
            .entry(from.to_string())
            .or_default()
            .push((to.to_string(), kinds.to_vec()));
    }

    fn has(&self, name: &str) -> bool {
        self.nodes.contains_key(name)
    }

    /// Direct dependencies over normal and build edges.
    fn direct(&self, name: &str) -> Vec<&str> {
        self.nodes
            .get(name)
            .map(|v| {
                v.iter()
                    .filter(|(_, k)| k.iter().any(|k| k.ships()))
                    .map(|(d, _)| d.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Workspace members, whatever their name.
    fn members(&self) -> Vec<&str> {
        self.members.iter().map(String::as_str).collect()
    }

    /// Closure from `start` over normal and build edges. The dependencies of crates in `walls`
    /// are not expanded (the wall crate itself is reached). Returns node -> predecessor.
    fn closure(&self, start: &str, walls: &[&str]) -> BTreeMap<String, String> {
        let mut parent: BTreeMap<String, String> = BTreeMap::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut queue: VecDeque<&str> = VecDeque::new();
        seen.insert(start);
        queue.push_back(start);
        while let Some(n) = queue.pop_front() {
            if n != start && walls.contains(&n) {
                continue;
            }
            for d in self.direct(n) {
                if seen.insert(d) {
                    parent.insert(d.to_string(), n.to_string());
                    queue.push_back(d);
                }
            }
        }
        parent
    }
}

fn path_to(parent: &BTreeMap<String, String>, start: &str, node: &str) -> String {
    let mut chain = vec![node.to_string()];
    let mut cur = node;
    while cur != start {
        match parent.get(cur) {
            Some(p) => {
                chain.push(p.clone());
                cur = p;
            }
            None => break,
        }
    }
    chain.reverse();
    chain.join(" -> ")
}

// ---- name sets (D-R0-20) ------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Set {
    Window,
    Gpu,
    Appkit,
    Objc,
}

fn in_window(n: &str) -> bool {
    matches!(
        n,
        "winit" | "raw-window-handle" | "raw-window-metal" | "tao"
    )
}

fn in_gpu(n: &str) -> bool {
    n.starts_with("wgpu") || matches!(n, "naga" | "metal")
}

fn in_appkit(n: &str) -> bool {
    matches!(
        n,
        "objc2-app-kit" | "muda" | "arboard" | "global-hotkey" | "objc2-user-notifications"
    ) || n.starts_with("cocoa")
}

fn in_objc(n: &str) -> bool {
    if in_appkit(n) {
        return false;
    }
    matches!(n, "objc2" | "block2" | "dispatch" | "dispatch2")
        || n.starts_with("objc2-")
        || n.starts_with("core-foundation")
        || n.starts_with("core-graphics")
        || n.starts_with("coreaudio")
}

impl Set {
    fn contains(self, n: &str) -> bool {
        match self {
            Set::Window => in_window(n),
            Set::Gpu => in_gpu(n),
            Set::Appkit => in_appkit(n),
            Set::Objc => in_objc(n),
        }
    }
}

// ---- rules --------------------------------------------------------------------------------

enum Cond {
    /// Nothing in `sets` or `names` is reachable, behind `walls`.
    NoReach {
        sets: &'static [Set],
        names: &'static [&'static str],
        walls: &'static [&'static str],
    },
    /// No direct normal or build dependency in `sets`.
    NoDirectIn(&'static [Set]),
    /// Direct normal and build dependencies are exactly this set.
    DirectExactly(&'static [&'static str]),
    /// Direct `inkterm-*` dependencies stay within this set.
    InktermWithin(&'static [&'static str]),
    /// None of these crates is reachable.
    NeverReaches(&'static [&'static str]),
}

struct Rule {
    id: &'static str,
    crates: &'static [&'static str],
    cond: Cond,
}

const TYPES: &str = "inkterm-types";
/// Every crate the table knows (today's and the planned ones). An unknown member fails R-12.
const KNOWN: &[&str] = &[
    "inkterm-input",
    "inkterm-workspace",
    "inkterm-config",
    "inkterm-audio",
    "inkterm-term",
    "inkterm-render",
    "inkterm-mux-proto",
    "inkterm-mux",
    "inkterm-app",
    "inkterm-types",
    "inkterm-core",
    "inkterm-macos",
];

const GUI: &[Set] = &[Set::Window, Set::Gpu, Set::Appkit];

static RULES: &[Rule] = &[
    Rule {
        id: "R-1",
        crates: &[
            "inkterm-term",
            "inkterm-config",
            "inkterm-workspace",
            "inkterm-input",
            "inkterm-audio",
            "inkterm-mux",
            "inkterm-mux-proto",
        ],
        cond: Cond::NoReach {
            sets: GUI,
            names: &[],
            walls: &[],
        },
    },
    Rule {
        id: "R-2",
        crates: &["inkterm-render"],
        cond: Cond::NoReach {
            sets: &[Set::Appkit],
            names: &["winit", "tao"],
            walls: &[],
        },
    },
    Rule {
        id: "R-3",
        crates: &["inkterm-config"],
        cond: Cond::NoReach {
            sets: &[Set::Objc],
            names: &[],
            walls: &["notify"],
        },
    },
    Rule {
        id: "R-4",
        crates: &["inkterm-audio"],
        cond: Cond::NoReach {
            sets: &[Set::Objc],
            names: &[],
            walls: &["rodio"],
        },
    },
    Rule {
        id: "R-5",
        crates: &["inkterm-render"],
        cond: Cond::NoReach {
            sets: &[Set::Objc],
            names: &[],
            walls: &["wgpu"],
        },
    },
    Rule {
        id: "R-6",
        crates: &[
            "inkterm-term",
            "inkterm-workspace",
            "inkterm-input",
            "inkterm-mux",
            "inkterm-mux-proto",
        ],
        cond: Cond::NoReach {
            sets: &[Set::Objc],
            names: &[],
            walls: &[],
        },
    },
    Rule {
        id: "R-7",
        crates: &[
            "inkterm-input",
            "inkterm-workspace",
            "inkterm-config",
            "inkterm-audio",
            "inkterm-term",
            "inkterm-render",
            "inkterm-mux-proto",
            "inkterm-mux",
            "inkterm-types",
            "inkterm-core",
        ],
        cond: Cond::NoDirectIn(&[Set::Objc, Set::Appkit]),
    },
    Rule {
        id: "R-8",
        crates: &["inkterm-input"],
        cond: Cond::DirectExactly(&[]),
    },
    Rule {
        id: "R-9",
        crates: &["inkterm-mux-proto"],
        cond: Cond::DirectExactly(&["serde", "serde_json"]),
    },
    Rule {
        id: "R-10",
        crates: &[
            "inkterm-input",
            "inkterm-workspace",
            "inkterm-config",
            "inkterm-audio",
            "inkterm-term",
            "inkterm-render",
            "inkterm-mux-proto",
        ],
        cond: Cond::InktermWithin(&[TYPES]),
    },
    Rule {
        id: "R-10",
        crates: &["inkterm-mux"],
        cond: Cond::InktermWithin(&["inkterm-term", "inkterm-mux-proto", TYPES]),
    },
    Rule {
        id: "R-11",
        crates: &["inkterm-render"],
        cond: Cond::NeverReaches(&["inkterm-term"]),
    },
    // R-12 (membership) is checked in `check` itself.
    Rule {
        id: "R-F1",
        crates: &[TYPES],
        cond: Cond::DirectExactly(&[]),
    },
    Rule {
        id: "R-F2",
        crates: &["inkterm-core"],
        cond: Cond::InktermWithin(&[
            TYPES,
            "inkterm-input",
            "inkterm-workspace",
            "inkterm-config",
        ]),
    },
    Rule {
        id: "R-F2",
        crates: &["inkterm-core"],
        cond: Cond::NoReach {
            sets: GUI,
            names: &[],
            walls: &[],
        },
    },
    Rule {
        id: "R-F2",
        crates: &["inkterm-core"],
        cond: Cond::NoReach {
            sets: &[Set::Objc],
            names: &[],
            walls: &["notify"],
        },
    },
    Rule {
        id: "R-F2",
        crates: &["inkterm-core"],
        cond: Cond::NeverReaches(&[
            "inkterm-term",
            "inkterm-render",
            "inkterm-audio",
            "inkterm-mux",
            "inkterm-app",
        ]),
    },
    Rule {
        id: "R-F3",
        crates: &["inkterm-macos"],
        cond: Cond::InktermWithin(&[TYPES, "inkterm-config"]),
    },
    Rule {
        id: "R-F3",
        crates: &["inkterm-macos"],
        cond: Cond::NoReach {
            sets: &[Set::Gpu],
            names: &[],
            walls: &[],
        },
    },
    Rule {
        id: "R-F3",
        crates: &["inkterm-macos"],
        cond: Cond::NeverReaches(&["inkterm-term", "inkterm-render"]),
    },
];

// R-F4: `inkterm-types` is an allowed direct dependency of term, render, workspace and config;
// R-10 already lists it for every library crate.

#[derive(Debug, PartialEq, Eq)]
struct Violation {
    rule: &'static str,
    krate: String,
    path: String,
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.rule, self.path)
    }
}

fn violation(rule: &'static str, krate: &str, path: String) -> Violation {
    Violation {
        rule,
        krate: krate.to_string(),
        path,
    }
}

/// Checks `graph` against `rules` (plus R-12). Rules of absent crates are skipped.
fn check(graph: &Graph, rules: &[Rule]) -> Vec<Violation> {
    let mut out = Vec::new();
    for member in graph.members() {
        if !KNOWN.contains(&member) {
            out.push(violation(
                "R-12",
                member,
                format!("{member} -> unclassified"),
            ));
        }
    }
    for rule in rules {
        for &krate in rule.crates {
            if !graph.has(krate) {
                continue;
            }
            match &rule.cond {
                Cond::NoReach { sets, names, walls } => {
                    let parent = graph.closure(krate, walls);
                    for node in parent.keys() {
                        if sets.iter().any(|s| s.contains(node)) || names.contains(&node.as_str()) {
                            out.push(violation(rule.id, krate, path_to(&parent, krate, node)));
                        }
                    }
                }
                Cond::NoDirectIn(sets) => {
                    for d in graph.direct(krate) {
                        if sets.iter().any(|s| s.contains(d)) {
                            out.push(violation(rule.id, krate, format!("{krate} -> {d}")));
                        }
                    }
                }
                Cond::DirectExactly(allowed) => {
                    let direct: BTreeSet<&str> = graph.direct(krate).into_iter().collect();
                    for d in &direct {
                        if !allowed.contains(d) {
                            out.push(violation(rule.id, krate, format!("{krate} -> {d}")));
                        }
                    }
                    for a in *allowed {
                        if !direct.contains(a) {
                            out.push(violation(rule.id, krate, format!("{krate} -> missing {a}")));
                        }
                    }
                }
                Cond::InktermWithin(allowed) => {
                    for d in graph.direct(krate) {
                        if d.starts_with("inkterm-") && !allowed.contains(&d) {
                            out.push(violation(rule.id, krate, format!("{krate} -> {d}")));
                        }
                    }
                }
                Cond::NeverReaches(names) => {
                    let parent = graph.closure(krate, &[]);
                    for node in parent.keys() {
                        if names.contains(&node.as_str()) {
                            out.push(violation(rule.id, krate, path_to(&parent, krate, node)));
                        }
                    }
                }
            }
        }
    }
    out
}

/// One note per rule id whose crate is absent from the graph.
fn inactive(graph: &Graph, rules: &[Rule]) -> Vec<String> {
    let mut notes = BTreeSet::new();
    for rule in rules {
        if rule.id.starts_with("R-F") {
            for &krate in rule.crates {
                if !graph.has(krate) {
                    notes.insert(format!("rule {} inactive: {krate} absent", rule.id));
                }
            }
        }
    }
    notes.into_iter().collect()
}

// ---- metadata -----------------------------------------------------------------------------

fn graph_from_metadata(json: &str) -> Graph {
    let meta: serde_json::Value = serde_json::from_str(json).expect("metadata is valid JSON");
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for p in meta["packages"].as_array().expect("packages[]") {
        names.insert(
            p["id"].as_str().expect("package id").to_string(),
            p["name"].as_str().expect("package name").to_string(),
        );
    }
    let mut graph = Graph::default();
    for id in meta["workspace_members"]
        .as_array()
        .expect("workspace_members[]")
    {
        graph
            .members
            .insert(names[id.as_str().expect("member id")].clone());
    }
    for node in meta["resolve"]["nodes"]
        .as_array()
        .expect("resolve.nodes[]")
    {
        let from = &names[node["id"].as_str().expect("node id")];
        graph.nodes.entry(from.clone()).or_default();
        for dep in node["deps"].as_array().expect("deps[]") {
            let to = &names[dep["pkg"].as_str().expect("dep pkg")];
            let kinds: Vec<Kind> = dep["dep_kinds"]
                .as_array()
                .expect("dep_kinds[]")
                .iter()
                .map(|k| match k["kind"].as_str() {
                    None => Kind::Normal,
                    Some("build") => Kind::Build,
                    Some("dev") => Kind::Dev,
                    Some(other) => panic!("unknown dependency kind {other}"),
                })
                .collect();
            graph.add(from, to, &kinds);
        }
    }
    graph
}

fn cargo_metadata(triple: &str) -> String {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--locked",
            "--all-features",
        ])
        .args(["--filter-platform", triple, "--manifest-path"])
        .arg(&manifest)
        .output()
        .expect("cargo metadata starts");
    assert!(
        out.status.success(),
        "cargo metadata failed for {triple}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("cargo metadata output is UTF-8")
}

#[test]
fn dependency_rules_hold() {
    let inputs: Vec<(String, String)> = match std::env::var_os("INKTERM_ARCH_METADATA") {
        Some(file) => {
            println!(
                "arch_rules: reading metadata from {}",
                file.to_string_lossy()
            );
            let json = std::fs::read_to_string(&file).expect("INKTERM_ARCH_METADATA is readable");
            vec![("INKTERM_ARCH_METADATA".to_string(), json)]
        }
        None => ["aarch64-apple-darwin", "x86_64-apple-darwin"]
            .iter()
            .map(|t| ((*t).to_string(), cargo_metadata(t)))
            .collect(),
    };
    let mut failures = Vec::new();
    for (label, json) in &inputs {
        let graph = graph_from_metadata(json);
        for note in inactive(&graph, RULES) {
            println!("arch_rules [{label}]: {note}");
        }
        for v in check(&graph, RULES) {
            failures.push(format!("[{label}] {v}"));
        }
    }
    assert!(
        failures.is_empty(),
        "dependency rule violations:\n{}",
        failures.join("\n")
    );
}

// ---- test layout (refactor step 1, `docs/specs/refactor-step1.md` 4.5) ------------------------

/// One cargo target of a workspace member, as `cargo metadata --no-deps` lists it.
#[derive(Clone, Debug)]
struct TargetInfo {
    member: String,
    kind: String,
    name: String,
    src_path: String,
    test: bool,
    doctest: bool,
}

/// The targets of every workspace member plus the directory of each member.
fn layout_from_metadata(json: &str) -> (Vec<TargetInfo>, Vec<(String, PathBuf)>) {
    let meta: serde_json::Value = serde_json::from_str(json).expect("metadata is valid JSON");
    let mut targets = Vec::new();
    let mut dirs = Vec::new();
    for p in meta["packages"].as_array().expect("packages[]") {
        let member = p["name"].as_str().expect("package name").to_string();
        let manifest = PathBuf::from(p["manifest_path"].as_str().expect("manifest_path"));
        dirs.push((
            member.clone(),
            manifest
                .parent()
                .expect("manifest has a parent")
                .to_path_buf(),
        ));
        for t in p["targets"].as_array().expect("targets[]") {
            for kind in t["kind"].as_array().expect("kind[]") {
                targets.push(TargetInfo {
                    member: member.clone(),
                    kind: kind.as_str().expect("kind").to_string(),
                    name: t["name"].as_str().expect("target name").to_string(),
                    src_path: t["src_path"].as_str().expect("src_path").to_string(),
                    test: t["test"].as_bool().expect("test flag"),
                    doctest: t["doctest"].as_bool().expect("doctest flag"),
                });
            }
        }
    }
    (targets, dirs)
}

/// `(member, module)` for the modules under `<member dir>/tests/it/`: `*.rs` files other than
/// `main.rs`, and directories with a `mod.rs` other than `common`.
fn it_modules(dirs: &[(String, PathBuf)]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (member, dir) in dirs {
        let Ok(entries) = std::fs::read_dir(dir.join("tests").join("it")) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if name != "common" && path.join("mod.rs").is_file() {
                    out.push((member.clone(), name));
                }
            } else if let Some(stem) = name.strip_suffix(".rs")
                && stem != "main"
            {
                out.push((member.clone(), stem.to_string()));
            }
        }
    }
    out.sort();
    out
}

/// Violations of R-T1..R-T4, sorted.
fn layout_violations(targets: &[TargetInfo], modules: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    let mut tests: BTreeMap<&str, Vec<&TargetInfo>> = BTreeMap::new();
    for t in targets {
        match t.kind.as_str() {
            "test" => tests.entry(t.member.as_str()).or_default().push(t),
            "lib" if t.doctest => out.push(format!(
                "R-T2: {} lib `{}` has doctests enabled (set `doctest = false` in its [lib])",
                t.member, t.name
            )),
            "bin" if t.test && t.name != "inkterm" && t.name != "esctest-harness" => {
                out.push(format!(
                    "R-T3: {} bin `{}` is a test target (set `test = false` on its [[bin]])",
                    t.member, t.name
                ));
            }
            _ => {}
        }
    }
    for (member, ts) in &tests {
        if ts.len() > 1 {
            let names: Vec<&str> = ts.iter().map(|t| t.name.as_str()).collect();
            out.push(format!(
                "R-T1: {member} has {} test targets ({}); only `it` (tests/it/main.rs) is allowed",
                ts.len(),
                names.join(", ")
            ));
        }
        for t in ts {
            if t.name != "it" || !t.src_path.ends_with("tests/it/main.rs") {
                out.push(format!(
                    "R-T1: {member} test target `{}` ({}) is not `it` at tests/it/main.rs",
                    t.name, t.src_path
                ));
            }
        }
    }
    let mut owners: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (member, module) in modules {
        owners
            .entry(module.as_str())
            .or_default()
            .insert(member.as_str());
    }
    for (module, members) in &owners {
        if members.len() > 1 {
            out.push(format!(
                "R-T4: module `{module}` is used by {} (stems must be unique across the workspace)",
                members.iter().copied().collect::<Vec<_>>().join(", ")
            ));
        }
    }
    out.sort();
    out
}

fn cargo_metadata_no_deps() -> String {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--locked",
            "--no-deps",
            "--manifest-path",
        ])
        .arg(&manifest)
        .output()
        .expect("cargo metadata starts");
    assert!(
        out.status.success(),
        "cargo metadata --no-deps failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("cargo metadata output is UTF-8")
}

#[test]
fn test_layout_holds() {
    let (targets, dirs) = layout_from_metadata(&cargo_metadata_no_deps());
    let modules = it_modules(&dirs);
    let v = layout_violations(&targets, &modules);
    assert!(
        v.is_empty(),
        "test layout violations (docs/specs/refactor-step1.md 4.5):\n{}",
        v.join("\n")
    );
}

#[cfg(test)]
mod layout_sensitivity {
    use super::*;

    fn target(member: &str, kind: &str, name: &str, test: bool, doctest: bool) -> TargetInfo {
        let src_path = if kind == "test" {
            format!("/w/{member}/tests/{name}/main.rs")
        } else {
            format!("/w/{member}/src/{name}.rs")
        };
        TargetInfo {
            member: member.to_string(),
            kind: kind.to_string(),
            name: name.to_string(),
            src_path,
            test,
            doctest,
        }
    }

    fn m(member: &str, module: &str) -> (String, String) {
        (member.to_string(), module.to_string())
    }

    #[test]
    fn clean_layout_has_no_violation() {
        let t = [
            target("a", "lib", "a", true, false),
            target("a", "test", "it", true, false),
            target("a", "bin", "tool", false, false),
            target("a", "bin", "inkterm", true, false),
        ];
        assert!(layout_violations(&t, &[m("a", "x"), m("b", "y")]).is_empty());
    }

    #[test]
    fn a_second_test_target_is_r_t1() {
        let t = [
            target("a", "test", "it", true, false),
            target("a", "test", "foo", true, false),
        ];
        let v = layout_violations(&t, &[]);
        assert!(
            v.iter()
                .any(|l| l.starts_with("R-T1: a has 2 test targets")),
            "{v:?}"
        );
        assert!(v.iter().any(|l| l.contains("`foo`")), "{v:?}");
    }

    #[test]
    fn a_lib_with_doctests_is_r_t2_and_a_testing_bin_is_r_t3() {
        let t = [
            target("a", "lib", "a", true, true),
            target("a", "bin", "tool", true, false),
        ];
        let v = layout_violations(&t, &[]);
        assert_eq!(v.len(), 2, "{v:?}");
        assert!(v[0].starts_with("R-T2: a lib `a`"), "{v:?}");
        assert!(v[1].starts_with("R-T3: a bin `tool`"), "{v:?}");
    }

    #[test]
    fn the_same_module_stem_in_two_members_is_r_t4() {
        let v = layout_violations(&[], &[m("a", "t_sec"), m("b", "t_sec"), m("a", "only_a")]);
        assert_eq!(v.len(), 1, "{v:?}");
        assert!(
            v[0].starts_with("R-T4: module `t_sec` is used by a, b"),
            "{v:?}"
        );
    }
}

#[cfg(test)]
mod sensitivity {
    use super::*;

    const N: &[Kind] = &[Kind::Normal];

    fn g(edges: &[(&str, &str, &[Kind])]) -> Graph {
        let mut graph = Graph::default();
        for (a, b, k) in edges {
            graph.add(a, b, k);
        }
        mark_members(&mut graph);
        graph
    }

    /// Every `inkterm-*` node counts as a workspace member in a synthetic graph.
    fn mark_members(graph: &mut Graph) {
        let names: Vec<String> = graph
            .nodes
            .keys()
            .filter(|n| n.starts_with("inkterm-"))
            .cloned()
            .collect();
        graph.members.extend(names);
    }

    fn lines(graph: &Graph) -> Vec<String> {
        check(graph, RULES)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn term_reaching_winit_is_r1() {
        let graph = g(&[("inkterm-term", "x", N), ("x", "winit", N)]);
        assert_eq!(lines(&graph), vec!["R-1: inkterm-term -> x -> winit"]);
    }

    #[test]
    fn carrier_wall_excuses_objc_only_behind_notify() {
        let ok = g(&[("inkterm-config", "notify", N), ("notify", "objc2", N)]);
        assert!(lines(&ok).is_empty());
        let bad = g(&[
            ("inkterm-config", "toml_edit", N),
            ("toml_edit", "objc2", N),
        ]);
        let l = lines(&bad);
        assert_eq!(l.len(), 1, "{l:?}");
        assert!(l[0].starts_with("R-3: inkterm-config -> "), "{l:?}");
    }

    #[test]
    fn render_dev_winit_ok_normal_winit_fails() {
        let dev = g(&[("inkterm-render", "winit", &[Kind::Dev])]);
        assert!(lines(&dev).is_empty());
        let normal = g(&[("inkterm-render", "winit", N)]);
        let l = lines(&normal);
        assert_eq!(l.len(), 1, "{l:?}");
        assert!(l[0].starts_with("R-2: inkterm-render -> "), "{l:?}");
    }

    #[test]
    fn mux_proto_extra_dependency_is_r9() {
        let graph = g(&[
            ("inkterm-mux-proto", "serde", N),
            ("inkterm-mux-proto", "serde_json", N),
            ("inkterm-mux-proto", "itoa", N),
        ]);
        let l = lines(&graph);
        assert_eq!(l.len(), 1, "{l:?}");
        assert!(l[0].starts_with("R-9: inkterm-mux-proto -> itoa"), "{l:?}");
    }

    #[test]
    fn unknown_member_and_future_crates() {
        let mut graph = Graph::default();
        graph.nodes.insert("inkterm-foo".to_string(), Vec::new());
        mark_members(&mut graph);
        let l = lines(&graph);
        assert_eq!(l, vec!["R-12: inkterm-foo -> unclassified"]);

        let graph = g(&[("inkterm-types", "serde", N)]);
        let l = lines(&graph);
        assert_eq!(l.len(), 1, "{l:?}");
        assert!(l[0].starts_with("R-F1: inkterm-types -> serde"), "{l:?}");

        let graph = g(&[("inkterm-term", "serde", N)]);
        assert!(lines(&graph).is_empty());
        let notes = inactive(&graph, RULES);
        assert_eq!(
            notes
                .iter()
                .filter(|n| n.contains("R-F2") && n.contains("inkterm-core"))
                .count(),
            1,
            "{notes:?}"
        );
    }

    #[test]
    fn build_edges_count() {
        let graph = g(&[("inkterm-term", "winit", &[Kind::Build])]);
        let l = lines(&graph);
        assert_eq!(l.len(), 1, "{l:?}");
        assert!(l[0].starts_with("R-1: inkterm-term -> "), "{l:?}");
    }

    #[test]
    fn carrier_wall_never_excuses_gui_sets() {
        let graph = g(&[
            ("inkterm-config", "notify", N),
            ("notify", "objc2-app-kit", N),
        ]);
        let l = lines(&graph);
        assert_eq!(l.len(), 1, "{l:?}");
        assert!(
            l[0].starts_with("R-1: inkterm-config -> notify -> objc2-app-kit"),
            "{l:?}"
        );
    }

    #[test]
    fn unclassified_member_without_prefix_fails_r12() {
        let mut graph = g(&[("xtask", "serde", N)]);
        graph.members.insert("xtask".to_string());
        assert_eq!(lines(&graph), vec!["R-12: xtask -> unclassified"]);
        // A non-member package of the same name is not a member and does not fail.
        let graph = g(&[("xtask", "serde", N)]);
        assert!(lines(&graph).is_empty());
    }
}
