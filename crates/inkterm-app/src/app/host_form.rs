//! The open form of a login, a gateway or a host: what its buttons do (FR-HOST-2 to FR-HOST-4). The
//! rules are in `hosts::form`, the window in `settings::host_form`.

use std::rc::Rc;

use objc2::MainThreadMarker;
use winit::event_loop::ActiveEventLoop;

use super::{App, UserEvent};
#[cfg(feature = "e2e-hooks")]
use crate::hosts::form::Key;
use crate::hosts::form::{Act, Form, Job, Kind, Look};
use crate::hosts::helper::{Order, wipe};
use crate::hosts::run::number;
use crate::hosts::{FormAnswer, HostEvent};
use crate::settings::host_form::{FormWindow, Spec};

/// The form on the screen; one at a time.
pub(super) struct OpenForm {
    /// Tells its events from those of an earlier form.
    id: u64,
    form: Form,
    view: FormWindow,
    /// The question whether the password is saved.
    check: Option<u64>,
    /// The helper's work for Save or Delete; then the file, then maybe the connection.
    work: Option<(u64, Job, bool)>,
}

impl OpenForm {
    /// Whether the keys go to it.
    pub(super) fn is_key(&self) -> bool {
        self.view.is_key()
    }

    /// Cmd+W.
    pub(super) fn close(&self) {
        self.view.close();
    }
}

impl App {
    /// Opens the form of the entry `id`, a new one without. A form that waits for the helper stays.
    pub(super) fn open_host_form(&mut self, kind: Kind, id: Option<&str>) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let hidden = self.opts.bench_hidden;
        if !hidden {
            inkterm_macos::macos::activate_app();
        }
        if let Some(open) = &self.host_form {
            let same = open.form.id() == id && open.form.kind() == kind;
            if same || open.work.is_some() {
                if !hidden {
                    open.view.show();
                }
                return;
            }
        }
        let list = self.hosts.list().clone();
        let Some(form) = Form::new(&list, kind, id, self.profile_names()) else {
            return self.host_failed("This entry is no longer in the list");
        };
        let number = number();
        let proxy = self.proxy.clone();
        let (title, intro) = form.title();
        let spec = Spec {
            title: title.to_owned(),
            intro: vec![intro.to_owned()],
            save: "Save",
            fields: form.fields(&list),
            delete: form.id().is_some(),
            connect: kind == Kind::Host,
        };
        let view = FormWindow::new(
            mtm,
            &spec,
            Box::new(move |act| {
                let _ = proxy.send_event(UserEvent::Host(None, HostEvent::Form(number, act)));
            }),
        );
        view.set_values(&form.values(&list));
        let mut open = OpenForm {
            id: number,
            form,
            view,
            check: None,
            work: None,
        };
        if let Some(item) = open.form.item() {
            open.check = Some(self.host_order(vec![Order::Has(item)]));
        }
        self.host_form = Some(open);
        self.host_form_changed();
        if let Some(open) = self.host_form.as_ref().filter(|_| !hidden) {
            open.view.show();
        }
    }

    /// Gives `orders` to the helper; the answer has the number returned.
    fn host_order(&self, orders: Vec<Order>) -> u64 {
        let ticket = number();
        let proxy = self.proxy.clone();
        self.hosts.order(ticket, orders, move |event| {
            let _ = proxy.send_event(UserEvent::Host(None, event));
        });
        ticket
    }

    /// The rows follow the values.
    fn host_form_changed(&mut self) {
        let Some(open) = &mut self.host_form else {
            return;
        };
        let list = self.hosts.list();
        let mut values = open.view.values();
        open.form.settle(&mut values);
        open.view.set_values(&values);
        let looks: Vec<Look> = open
            .form
            .fields(&list)
            .iter()
            .map(|f| open.form.look(&list, &values, f.key))
            .collect();
        let summary = open.form.summary(&list, &values);
        open.view.show_rows(&looks, summary.as_deref());
    }

    /// Something happened in the form `id`.
    pub(super) fn host_form_act(&mut self, el: &ActiveEventLoop, id: u64, act: Act) {
        let Some(open) = self.host_form.as_mut().filter(|f| f.id == id) else {
            return;
        };
        // While the helper works only closing counts: the work itself is then finished without
        // the window.
        if open.work.is_some() && act != Act::Cancel {
            return;
        }
        match act {
            Act::Changed => {
                open.view.set_error(None, None);
                self.host_form_changed();
            }
            Act::Press(key) => {
                let mut values = open.view.values();
                open.form.press(key, &mut values);
                open.view.set_values(&values);
                open.view.set_error(None, None);
                self.host_form_changed();
            }
            Act::Save | Act::Connect => {
                let mut password = open.view.secret();
                let job = open
                    .form
                    .save(&self.hosts.list(), &open.view.values(), &password);
                wipe(&mut password);
                match job {
                    Ok(job) => self.host_form_run(el, job, act == Act::Connect),
                    Err((key, text)) => {
                        // It may be in a part that is closed.
                        if let Some(key) = key {
                            open.form.reveal(key);
                        }
                        self.host_form_changed();
                        if let Some(open) = &self.host_form {
                            open.view.set_error(Some(&text), key);
                        }
                    }
                }
            }
            Act::Delete => {
                let asked = open.form.delete_question(&self.hosts.list());
                match asked {
                    Ok(question) => {
                        let detail = if open.form.item().is_some() {
                            "Its password is removed from the Keychain."
                        } else {
                            ""
                        };
                        open.view.ask_delete(&question, detail);
                    }
                    Err(why) => open.view.set_error(Some(&why), None),
                }
            }
            Act::DeleteNow => {
                // The list may have changed since the question.
                if let Err(why) = open.form.delete_question(&self.hosts.list()) {
                    open.view.set_error(Some(&why), None);
                } else if let Some(job) = open.form.delete() {
                    self.host_form_run(el, job, false);
                }
            }
            Act::Cancel => {
                if open.work.is_none() {
                    self.host_form = None;
                }
            }
        }
    }

    /// The helper first, then the file.
    fn host_form_run(&mut self, el: &ActiveEventLoop, mut job: Job, connect: bool) {
        let orders = std::mem::take(&mut job.orders);
        if orders.is_empty() {
            self.host_form_done(el, &job, connect);
            return;
        }
        let ticket = self.host_order(orders);
        if let Some(open) = &mut self.host_form {
            open.view.set_error(None, None);
            open.view.set_busy(true);
            open.work = Some((ticket, job, connect));
        }
    }

    /// The helper answered.
    pub(super) fn host_form_answer(&mut self, el: &ActiveEventLoop, answer: FormAnswer) {
        let Some(open) = &mut self.host_form else {
            return;
        };
        if open.check == Some(answer.ticket) {
            open.check = None;
            open.form.saved = answer.ok.then_some(!answer.missing);
            self.host_form_changed();
            return;
        }
        let Some((_, job, connect)) = open.work.take_if(|w| w.0 == answer.ticket) else {
            return;
        };
        open.view.set_busy(false);
        if answer.ok {
            self.host_form_done(el, &job, connect);
            return;
        }
        let text = if answer.cancelled {
            "Touch ID was cancelled. Nothing was changed."
        } else {
            "The Keychain did not take the change. Nothing was changed."
        };
        open.view.set_error(Some(text), None);
    }

    /// Writes the file, closes the form and connects when asked.
    fn host_form_done(&mut self, el: &ActiveEventLoop, job: &Job, connect: bool) {
        if let Some(item) = &job.fresh {
            self.hosts.release(item);
        }
        let edited = Rc::clone(&self.hosts).edit(|file| job.apply(file));
        if let Err(text) = edited {
            tracing::warn!("hosts: the file was not changed");
            if let Some(open) = &self.host_form {
                open.view.set_error(Some(&text), None);
            }
            return;
        }
        self.host_form = None;
        self.hosts_shown();
        if let Some(host) = job.host().filter(|_| connect) {
            self.host_connect(el, None, host, false);
        }
    }

    /// `fill FIELD TEXT`, `press BUTTON`, `act NAME` and `formshot FILE` of a scripted run.
    #[cfg(feature = "e2e-hooks")]
    pub(super) fn host_form_step(&mut self, el: &ActiveEventLoop, word: &str, arg: &str) {
        let Some(open) = &self.host_form else {
            tracing::warn!("hosts: no form is open");
            return;
        };
        let id = open.id;
        match word {
            "fill" => {
                let (key, text) = arg.split_once(' ').unwrap_or((arg, ""));
                let Some(key) = key_of(key) else {
                    tracing::warn!(key, "hosts: unknown field");
                    return;
                };
                open.view.fill(key, text);
                self.host_form_act(el, id, Act::Changed);
            }
            "press" => {
                if let Some(key) = key_of(arg) {
                    self.host_form_act(el, id, Act::Press(key));
                }
            }
            "act" => {
                let act = match arg {
                    "save" => Act::Save,
                    "connect" => Act::Connect,
                    "delete" => Act::DeleteNow,
                    _ => Act::Cancel,
                };
                self.host_form_act(el, id, act);
            }
            _ => {
                #[cfg(debug_assertions)]
                if let Err(e) = open
                    .view
                    .png()
                    .and_then(|b| std::fs::write(arg, b).map_err(|e| e.to_string()))
                {
                    tracing::warn!("hosts: no picture of the form: {e}");
                }
            }
        }
    }
}

/// The field a script means: a name, for a server with its place behind it (`at.0`).
#[cfg(feature = "e2e-hooks")]
fn key_of(word: &str) -> Option<Key> {
    let (name, at) = word.split_once('.').unwrap_or((word, "0"));
    let i: u8 = at.parse().ok()?;
    Some(match name {
        "name" => Key::Name,
        "address" => Key::Address,
        "group" => Key::Group,
        "through" => Key::Through,
        "login" => Key::Login,
        "domain" => Key::Domain,
        "user" => Key::User,
        "password" => Key::Password,
        "way" => Key::Way,
        "command" => Key::Command,
        "at" => Key::At(i),
        "account" => Key::Account(i),
        "hosts" => Key::HostAccount,
        "fold" => Key::Fold(i),
        "remove" => Key::Card(i),
        "add" => Key::Add,
        "more" => Key::More,
        _ => return None,
    })
}
