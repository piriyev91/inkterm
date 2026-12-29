//! The open form of a gateway or a host: what its buttons do (FR-HOST-2, FR-HOST-3). The rules are
//! in `hosts::form`, the window in `settings::host_form`.

use std::rc::Rc;

use objc2::MainThreadMarker;
use winit::event_loop::ActiveEventLoop;

use super::{App, UserEvent};
use crate::hosts::form::{Act, Edit, Form, Job, Key};
use crate::hosts::helper::{Order, wipe};
use crate::hosts::{FormAnswer, HostEvent};
use crate::settings::host_form::{FormWindow, Shown, Spec};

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

/// The next number for a form or for work of the helper.
fn number() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl App {
    /// Opens the form of the gateway or host `id`, a new one without. A form that waits for the
    /// helper stays.
    pub(super) fn open_host_form(&mut self, id: Option<&str>, gateway: bool) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let hidden = self.opts.bench_hidden;
        if !hidden {
            inkterm_macos::macos::activate_app();
        }
        if let Some(open) = &self.host_form {
            let same = open.form.id() == id && open.form.is_gateway() == gateway;
            if same || open.work.is_some() {
                if !hidden {
                    open.view.show();
                }
                return;
            }
        }
        let list = self.hosts.list().clone();
        let Some(form) = Form::new(&list, id, gateway, self.profile_names()) else {
            return self.host_failed("This entry is no longer in the list");
        };
        let number = number();
        let proxy = self.proxy.clone();
        let spec = Spec {
            title: if gateway { "Gateway" } else { "Host" },
            fields: form.fields(&list),
            delete: form.id().is_some(),
            connect: !gateway,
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
        let Some(open) = &self.host_form else { return };
        let list = self.hosts.list();
        let mut values = open.view.values();
        open.form.settle(&list, &mut values);
        open.view.set_values(&values);
        let rows: Vec<Shown> = open
            .form
            .fields(&list)
            .iter()
            .map(|f| Shown {
                key: f.key,
                on: open.form.shown(&list, &values, f.key),
                note: open.form.note(&values, f.key),
                hint: open.form.hint(&list, &values, f.key),
            })
            .collect();
        open.view
            .show_rows(&rows, open.form.way(&list, &values).as_deref());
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
            Act::Save | Act::Connect => {
                let mut password = open.view.password();
                let job = open
                    .form
                    .save(&self.hosts.list(), &open.view.values(), &password);
                wipe(&mut password);
                match job {
                    Ok(job) => self.host_form_run(el, job, act == Act::Connect),
                    Err(p) => open.view.set_error(Some(&p.text), Some(Key::of(&p))),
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
        let edited = Rc::clone(&self.hosts).edit(|file| job.edit.apply(file));
        if let Err(text) = edited {
            tracing::warn!("hosts: the file was not changed");
            if let Some(open) = &self.host_form {
                open.view.set_error(Some(&text), None);
            }
            return;
        }
        self.host_form = None;
        self.hosts_shown();
        if let (true, Edit::SetHost(h)) = (connect, &job.edit) {
            self.host_connect(el, None, &h.id, false);
        }
    }

    /// `fill FIELD TEXT`, `act NAME` and `formshot FILE` of a scripted run.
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
                let key = match key {
                    "name" => Key::Name,
                    "address" => Key::Address,
                    "user" => Key::User,
                    "account" => Key::Account,
                    "group" => Key::Group,
                    "password" => Key::Password,
                    _ => Key::Port,
                };
                open.view.fill(key, text);
                self.host_form_act(el, id, Act::Changed);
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
