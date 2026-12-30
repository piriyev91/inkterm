//! Hosts and gateways in the app (`docs/specs/hosts.md`): the list of `hosts.toml`, the start of a
//! connection and its end. What to run is decided in `inkterm_core::hosts`; the passwords belong to
//! the helper (`helper`), the marks of a connection to `folder`.

mod folder;
pub(crate) mod form;
pub(crate) mod helper;
pub(crate) mod run;

use std::cell::{Cell, Ref, RefCell};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use inkterm_config::diag::Diagnostic;
use inkterm_config::hosts::{FILE, Host, Hosts, Login, parse};
use inkterm_config::store::{Policy, SaveError, edit_text};
use inkterm_core::hosts::connect::{
    Hop, Plan, Typed, alias, item_head, items, login_item, names, plan,
};

use crate::cli::Options;
use folder::{Folders, Question};
use helper::{Answer, Order, Secret};
use run::Reason;

/// The program of a connection.
const SSH: &str = "/usr/bin/ssh";
/// The helper's file, beside the app's own.
const HELPER: &str = "inkterm-askpass";

/// Something for the application from a window, the menu, the watcher or the helper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostEvent {
    /// Connect to the host with this id; `another` opens one more pane of an open host.
    Connect {
        /// The host's id.
        id: String,
        /// One more pane.
        another: bool,
    },
    /// Open the form of a host (`None`: a new one).
    EditHost(Option<String>),
    /// Open the form of a gateway (`None`: a new one).
    EditGateway(Option<String>),
    /// Open the form of a login (`None`: a new one).
    EditLogin(Option<String>),
    /// Send the saved password of this item again.
    Release(String),
    /// The file changed on disk.
    Changed,
    /// The password of this item was saved again: it is no longer on hold.
    Kept(String),
    /// The helper ended the work of the open form.
    Saved(FormAnswer),
    /// Something happened in the form with this number.
    Form(u64, form::Act),
    /// A step of a scripted run (`INKTERM_HOSTS_E2E`).
    #[cfg(feature = "e2e-hooks")]
    Step(String),
}

/// The helper's answer for a form, without a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormAnswer {
    /// The number the form gave to this work.
    pub ticket: u64,
    /// The helper did it, or there was no item to do it to.
    pub ok: bool,
    /// There is no such item.
    pub missing: bool,
    /// The person refused Touch ID.
    pub cancelled: bool,
}

impl FormAnswer {
    pub(crate) fn new(ticket: u64, answer: Answer) -> Self {
        Self {
            ticket,
            ok: matches!(answer, Answer::Done | Answer::Missing),
            missing: answer == Answer::Missing,
            cancelled: answer == Answer::Cancelled,
        }
    }
}

/// What a pane keeps of its host.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct HostPane {
    /// The host's id.
    pub(crate) id: String,
    /// The connect folder; `None` when the pane is not connected or needs none.
    pub(crate) nonce: Option<String>,
    /// The pane is held and Enter connects again (FR-HOST-10).
    pub(crate) retry: bool,
}

/// What a host pane is started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Start {
    /// The program and its arguments; no shell.
    pub(crate) command: Vec<String>,
    /// For the helper; empty when no password is saved for the way.
    pub(crate) env: Vec<(String, String)>,
    /// The host's name, for the pane.
    pub(crate) name: String,
    pub(crate) pane: HostPane,
    /// What Inkterm follows until the host is reached; `None` for a command of one's own.
    pub(crate) way: Option<Way>,
    /// What the person should know: a helper that is not there.
    pub(crate) note: Option<String>,
}

/// The way of one connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Way {
    /// The logins of the local `ssh`.
    pub(crate) hops: Vec<Hop>,
    /// What is typed behind them.
    pub(crate) typed: Vec<Typed>,
    /// The servers in order, the host last.
    pub(crate) names: Vec<String>,
}

/// The programs of this run.
#[derive(Debug, Clone, Default)]
pub(crate) struct Programs {
    /// `None`: this run never connects.
    pub(crate) ssh: Option<PathBuf>,
    pub(crate) helper: PathBuf,
}

impl Programs {
    /// `/usr/bin/ssh` and the helper beside the app. An automation run never connects: it has no
    /// `ssh`, or the stub that `INKTERM_SSH_EXE` names in a build with `e2e-hooks`.
    pub(crate) fn of(opts: &Options) -> Self {
        let exe = std::env::current_exe().unwrap_or_default();
        #[cfg(feature = "e2e-hooks")]
        let (ssh, helper) = (
            std::env::var_os("INKTERM_SSH_EXE").map(PathBuf::from),
            std::env::var_os("INKTERM_ASKPASS_EXE").map(PathBuf::from),
        );
        #[cfg(not(feature = "e2e-hooks"))]
        let (ssh, helper) = (None, None);
        Self {
            ssh: ssh
                .or_else(|| (!crate::instance::is_automation(opts)).then(|| PathBuf::from(SSH))),
            helper: helper.unwrap_or_else(|| exe.with_file_name(HELPER)),
        }
    }
}

/// The hosts of this run, shared by the windows on the main thread.
#[derive(Debug)]
pub(crate) struct Hub {
    file: Option<PathBuf>,
    list: RefCell<Hosts>,
    /// The hosts with a connected pane, in any window.
    open: RefCell<BTreeSet<String>>,
    /// A connection started or ended since the application looked.
    touched: Cell<bool>,
    folders: RefCell<Folders>,
    pub(crate) programs: Programs,
}

impl Default for Hub {
    /// No list, no connection: a window before the application gives it the real one.
    fn default() -> Self {
        Self::new(None, Programs::default(), PathBuf::new(), None)
    }
}

impl Hub {
    /// The list beside the config file `config`; `state` is the folder of the session file.
    pub(crate) fn new(
        config: Option<&Path>,
        programs: Programs,
        root: PathBuf,
        state: Option<&Path>,
    ) -> Self {
        Self {
            file: config.map(|c| c.with_file_name(FILE)),
            list: RefCell::default(),
            open: RefCell::default(),
            touched: Cell::new(false),
            folders: RefCell::new(Folders::new(root, state.map(|s| s.join("hosts-on-hold")))),
            programs,
        }
    }

    /// `hosts.toml`.
    pub(crate) fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// The list in force.
    pub(crate) fn list(&self) -> Ref<'_, Hosts> {
        self.list.borrow()
    }

    /// Whether the host `id` has a connected pane in any window.
    pub(crate) fn is_open(&self, id: &str) -> bool {
        self.open.borrow().contains(id)
    }

    /// A connection started or ended: the application looks at the panes once.
    pub(crate) fn touch(&self) {
        self.touched.set(true);
    }

    /// Whether to look, once.
    pub(crate) fn take_touched(&self) -> bool {
        self.touched.take()
    }

    /// The hosts with a connected pane now.
    pub(crate) fn set_open(&self, open: BTreeSet<String>) {
        *self.open.borrow_mut() = open;
    }

    /// Reads the file again. A faulty file keeps the last good list.
    ///
    /// # Errors
    /// The located errors of the file, for the banner.
    pub(crate) fn reload(&self) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
        let Some(file) = self.file() else {
            return Ok(Vec::new());
        };
        let text = match inkterm_config::read_text(file) {
            Ok(Some(t)) => t,
            // Removed: the list stays, as the settings do.
            Ok(None) => return Ok(Vec::new()),
            Err(e) => {
                return Err(vec![Diagnostic::unplaced(
                    Some(file),
                    format!("cannot read: {e}"),
                )]);
            }
        };
        let (list, warnings) = parse(&text, Some(file))?;
        if *self.list.borrow() != list {
            *self.list.borrow_mut() = list;
        }
        Ok(warnings)
    }

    /// Changes the file with `edit` and takes the new list. The new text has to be a good file.
    ///
    /// # Errors
    /// The text for the form.
    pub(crate) fn edit(
        &self,
        edit: impl Fn(&str) -> Result<String, inkterm_config::edit::EditError>,
    ) -> Result<(), String> {
        let file = self
            .file()
            .ok_or_else(|| "There is no config folder (HOME is not set)".to_owned())?;
        let policy = Policy {
            uid: inkterm_macos::macos::effective_uid(),
        };
        let mut next = Hosts::default();
        edit_text(file, policy, |old| {
            let new = edit(old).map_err(|e| e.to_string())?;
            next = parse(&new, None)
                .map_err(|e| e.first().map_or_else(String::new, |d| d.message.clone()))?
                .0;
            Ok(new)
        })
        .map_err(|e| match e {
            SaveError::Edit(m) => m,
            other => other.to_string(),
        })?;
        *self.list.borrow_mut() = next;
        Ok(())
    }

    /// Whether the password of `item` waits for the person's word.
    pub(crate) fn is_held(&self, item: &str) -> bool {
        self.folders.borrow().is_held(item)
    }

    /// The login of the Keychain item `item`.
    pub(crate) fn login_of(&self, item: &str) -> Option<Login> {
        let list = self.list();
        list.logins
            .iter()
            .find(|l| login_item(&l.id) == item)
            .cloned()
    }

    /// Whether the local `ssh` of a connection is logged in; `None` when its folder is gone.
    pub(crate) fn logged_in(&self, nonce: &str) -> Option<bool> {
        self.folders.borrow().logged_in(nonce)
    }

    /// The question the person is asked on the terminal of a connection now.
    pub(crate) fn asks(&self, nonce: &str) -> Option<Question> {
        self.folders.borrow().asks(nonce)
    }

    /// Why the person is asked for the password of `item`.
    pub(crate) fn reason(&self, item: &str) -> Reason {
        let mut folders = self.folders.borrow_mut();
        if !folders.adopt().is_empty() {
            self.touch();
        }
        if folders.is_held(item) {
            Reason::Held
        } else {
            Reason::NotSaved
        }
    }

    /// The typed answer `n` was accepted, or was not sent after all.
    pub(crate) fn passed(&self, nonce: &str, n: usize) {
        self.folders.borrow().passed(nonce, n);
    }

    /// The typed answer `n` was refused; `true`: it was the saved password, now on hold.
    pub(crate) fn refused(&self, nonce: &str, n: usize) -> bool {
        self.touch();
        self.folders.borrow_mut().refused(nonce, n)
    }

    /// Asks the helper for the saved password of the typed command `n`.
    pub(crate) fn give(&self, nonce: &str, n: usize) -> std::sync::mpsc::Receiver<Option<Secret>> {
        helper::give(&self.programs.helper, &self.folders.borrow().dir(nonce), n)
    }

    /// Saves `password`, which a server has just accepted, in the login of `item` (D451).
    pub(crate) fn keep(
        &self,
        item: String,
        password: &Secret,
        post: impl FnOnce(HostEvent) + Send + 'static,
    ) {
        let Some(login) = self.login_of(&item) else {
            return;
        };
        let orders = vec![Order::Set(
            item.clone(),
            password.behind(&item_head(&login)),
        )];
        helper::run_all(self.programs.helper.clone(), orders, move |a| {
            if a == Answer::Done {
                post(HostEvent::Kept(item));
            }
        });
    }

    /// The person wants the password of `item` sent again, or gave a new one.
    pub(crate) fn release(&self, item: &str) {
        self.folders.borrow_mut().release(item);
    }

    /// Prepares a connection to the host `id`: its folder and the command of its pane.
    ///
    /// # Errors
    /// The text for the notice.
    pub(crate) fn start(&self, id: &str) -> Result<Start, String> {
        let list = self.list();
        let host: &Host = list
            .host(id)
            .ok_or_else(|| "This host is no longer in the list".to_owned())?;
        let way = plan(&list, host).map_err(|p| format!("{}: {p}", host.name))?;
        let mut out = Start {
            command: Vec::new(),
            env: Vec::new(),
            name: host.name.clone(),
            pane: HostPane {
                id: host.id.clone(),
                ..HostPane::default()
            },
            way: None,
            note: None,
        };
        let ssh = self
            .programs
            .ssh
            .as_deref()
            .ok_or_else(|| "This run does not connect".to_owned())?;
        let (hops, typed) = match &way {
            Plan::Command(argv) => {
                out.command.clone_from(argv);
                return Ok(out);
            }
            Plan::Ssh { hops, typed } => (hops, typed),
        };
        let folders = self.folders.borrow();
        let nonce = folders
            .make(hops, typed)
            .map_err(|e| format!("The connection could not be prepared: {e}"))?;
        let dir = folders.dir(&nonce);
        out.command = vec![
            ssh.to_string_lossy().into_owned(),
            "-F".to_owned(),
            dir.join("config").to_string_lossy().into_owned(),
            alias(hops).unwrap_or_default().to_owned(),
        ];
        out.pane.nonce = Some(nonce);
        out.way = Some(Way {
            hops: hops.clone(),
            typed: typed.clone(),
            names: names(&list, host),
        });
        // Without a login of the list everything is as `ssh` has it.
        if hops.iter().all(|h| h.user.is_none()) {
            return Ok(out);
        }
        if !self.programs.helper.is_file() {
            tracing::warn!("hosts: the password helper is not beside the app");
            if !items(&way).is_empty() {
                out.note = Some("The password helper is missing: type the password".to_owned());
            }
            return Ok(out);
        }
        out.env = [
            ("SSH_ASKPASS", self.programs.helper.as_path()),
            ("SSH_ASKPASS_REQUIRE", Path::new("force")),
            ("INKTERM_CONNECT_DIR", dir.as_path()),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_string_lossy().into_owned()))
        .into();
        Ok(out)
    }

    /// The connection of `pane` is over; returns whether a password went on hold.
    pub(crate) fn end(&self, pane: &mut HostPane) -> bool {
        self.touch();
        let Some(nonce) = pane.nonce.take() else {
            return false;
        };
        !self.folders.borrow_mut().end(&nonce).is_empty()
    }

    /// Ends the connections of earlier runs that no pane has.
    pub(crate) fn sweep(&self, live: &BTreeSet<String>) {
        self.folders.borrow_mut().sweep(live);
        self.touch();
    }

    /// Runs `orders` for the open form on a thread; the answer comes back through `post`.
    pub(crate) fn order(
        &self,
        ticket: u64,
        orders: Vec<Order>,
        post: impl FnOnce(HostEvent) + Send + 'static,
    ) {
        helper::run_all(self.programs.helper.clone(), orders, move |a| {
            post(HostEvent::Saved(FormAnswer::new(ticket, a)));
        });
    }
}

/// The name in the session file, when it is one [`Folders`] gives.
pub(crate) fn checked_nonce(s: Option<&str>) -> Option<String> {
    s.filter(|n| folder::valid_nonce(n)).map(str::to_owned)
}

/// Whether the pane stays and offers to connect again (FR-HOST-10): `ssh` ends with 255 when it was
/// refused or cut off, and by a signal (no code) when the helper had no answer (D432).
pub(crate) fn offers_retry(status: Option<i32>) -> bool {
    matches!(status, None | Some(255))
}

/// The line of a held host pane.
pub(crate) fn hold_text(status: Option<i32>, refused: bool) -> String {
    match (status, refused) {
        (_, true) => "[the login was refused - Enter: connect again]",
        (Some(_), false) => "[the connection ended - Enter: connect again]",
        (None, false) => "[not connected - Enter: connect]",
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"
[logins.main]
user = "ink"
[gateways.pam]
name = "PAM"
login = "main"
[[gateways.pam.steps]]
address = "pam.example.net"
next = "name"
account = "root"
[[hosts]]
id = "app"
address = "10.0.0.11"
through = "pam"
[[hosts]]
id = "edge"
address = "edge.example.net"
"#;

    fn hub(dir: &Path) -> Hub {
        std::fs::write(dir.join("hosts.toml"), LIST).unwrap();
        std::fs::write(dir.join("askpass"), "").unwrap();
        let hub = Hub::new(
            Some(&dir.join("inkterm.toml")),
            Programs {
                ssh: Some(dir.join("ssh-stub")),
                helper: dir.join("askpass"),
            },
            dir.join("i").join("connect"),
            Some(&dir.join("state")),
        );
        assert_eq!(hub.reload(), Ok(Vec::new()));
        hub
    }

    #[test]
    fn a_host_behind_the_pam() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub(dir.path());
        let mut s = hub.start("app").unwrap();
        let folder = dir
            .path()
            .join("i/connect")
            .join(s.pane.nonce.as_ref().unwrap());
        let folder = folder.to_str().unwrap();
        assert_eq!(
            s.command[1..],
            ["-F", &format!("{folder}/config"), "pam.example.net"]
        );
        assert!(s.command[0].ends_with("ssh-stub"));
        let names: Vec<&str> = s.env.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            names,
            ["SSH_ASKPASS", "SSH_ASKPASS_REQUIRE", "INKTERM_CONNECT_DIR"]
        );
        assert_eq!(s.env[2].1, folder);
        assert_eq!(s.note, None);
        assert_eq!(s.way.as_ref().unwrap().names, ["PAM server", "10.0.0.11"]);
        // Refused: the password is on hold.
        std::fs::rename(format!("{folder}/ticket.1"), format!("{folder}/sent.1")).unwrap();
        assert!(hub.end(&mut s.pane));
        assert!(!hub.end(&mut s.pane), "only once");
        assert!(hub.is_held("login-main"));
        hub.release("login-main");
        assert!(!hub.is_held("login-main"));
        assert_eq!(hub.login_of("login-main").unwrap().user, "ink");
    }

    #[test]
    fn a_direct_host_with_a_key_needs_no_helper() {
        let dir = tempfile::tempdir().unwrap();
        let s = hub(dir.path()).start("edge").unwrap();
        assert!(s.env.is_empty() && s.note.is_none());
        assert_eq!(s.command.last().unwrap(), "edge.example.net");
    }

    #[test]
    fn a_run_without_ssh_never_connects() {
        let dir = tempfile::tempdir().unwrap();
        let mut hub = hub(dir.path());
        hub.programs.ssh = None;
        assert!(hub.start("app").is_err());
        assert!(!dir.path().join("i").exists(), "no folder either");
        assert!(Hub::default().list().is_empty());
        let args = |a: &[&str]| crate::cli::parse(a.iter().map(|s| (*s).to_owned()));
        let Ok(crate::cli::Parsed::Run(o)) = args(&["--bench-hidden", "--exit-after", "1"]) else {
            panic!("the flags of an automation run");
        };
        assert_eq!(
            Programs::of(&o).ssh,
            std::env::var_os("INKTERM_SSH_EXE").map(PathBuf::from)
        );
    }

    #[test]
    fn a_faulty_file_keeps_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub(dir.path());
        std::fs::write(
            dir.path().join("hosts.toml"),
            "[[hosts]]\naddress = \"-x\"\n",
        )
        .unwrap();
        let e = hub.reload().unwrap_err();
        assert_eq!(e[0].line, 1);
        assert_eq!(hub.list().hosts.len(), 2);
        // An edit from a form does not make it worse.
        assert!(hub.edit(|t| Ok(format!("{t}x = "))).is_err());
        std::fs::write(dir.path().join("hosts.toml"), LIST).unwrap();
        hub.edit(|t| inkterm_config::hosts::remove_host(t, "edge"))
            .unwrap();
        assert_eq!(hub.list().hosts.len(), 1);
    }

    #[test]
    fn the_ends() {
        assert!(offers_retry(None) && offers_retry(Some(255)));
        assert!(!offers_retry(Some(0)) && !offers_retry(Some(130)));
        assert!(checked_nonce(Some("../x")).is_none());
    }
}
