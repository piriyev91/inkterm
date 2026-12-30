//! The window with the question of a server on the way (FR-HOST-9): a code, or a password that is
//! not saved or was refused. One at a time; it goes when the question goes. What is typed goes to
//! the pane that asks and nowhere else.

use objc2::MainThreadMarker;

use super::{App, UserEvent};
use crate::hosts::HostEvent;
use crate::hosts::form::{Act, Field, Input, Key, Look, Values};
use crate::hosts::helper::{Secret, wipe};
use crate::hosts::run::Ask;
use crate::layout::tree::PaneId;
use crate::settings::host_form::{FormWindow, Spec};
use inkterm_core::hosts::ask::Kind;

/// The open question.
pub(super) struct OpenAsk {
    /// The number of its [`Ask`].
    id: u64,
    kind: Kind,
    view: FormWindow,
}

impl OpenAsk {
    /// Whether the keys go to it.
    pub(super) fn is_key(&self) -> bool {
        self.view.is_key()
    }

    /// Cmd+W.
    pub(super) fn close(&self) {
        self.view.close();
    }
}

/// The fields of the window and what is under them. `login`: the login a password can be saved in.
fn rows(kind: Kind, login: Option<&str>) -> Vec<(Field, Look)> {
    let row = |key, label, input, note: Option<String>| {
        let look = Look {
            on: true,
            note,
            ..Look::default()
        };
        (Field { key, label, input }, look)
    };
    let mut out = vec![match kind {
        Kind::Password => row(Key::Password, "Password", Input::Secret, None),
        Kind::Hidden => row(Key::Password, "Answer", Input::Secret, None),
        Kind::Code => row(
            Key::Code,
            "Code",
            Input::Text,
            Some("The one-time code (OTP), for example from your authenticator app.".to_owned()),
        ),
    }];
    if let Some(login) = login {
        let note = Some(format!("For {login}, in the macOS Keychain."));
        out.push(row(Key::Keep, "Save it in the login", Input::Check, note));
    }
    out
}

impl App {
    /// Opens the window for the first question that waits, and closes it with its question.
    pub(super) fn host_ask_settle(&mut self) {
        let asks = || {
            self.wins
                .iter()
                .flat_map(|(w, win)| win.host_asks().map(move |(p, a)| (*w, p, a)))
        };
        if let Some(open) = &self.host_ask
            && asks().any(|(_, _, a)| a.id == open.id)
        {
            return;
        }
        let next = asks()
            .min_by_key(|(_, _, a)| a.id)
            .map(|(_, p, a)| (p, a.clone()));
        self.host_ask = None;
        if let Some((pane, ask)) = next {
            self.host_ask = self.host_ask_open(pane, &ask);
        }
    }

    fn host_ask_open(&self, pane: PaneId, ask: &Ask) -> Option<OpenAsk> {
        let mtm = MainThreadMarker::new()?;
        let item = ask.item.as_deref();
        let login = item.and_then(|i| self.hosts.login_of(i)).map(|l| l.name());
        let (fields, looks): (Vec<Field>, Vec<Look>) =
            rows(ask.kind, login.as_deref()).into_iter().unzip();
        let spec = Spec {
            title: format!("Connecting to {}", ask.host),
            intro: vec![ask.strip.clone(), ask.text.clone()],
            fields,
            save: if ask.kind == Kind::Password {
                "Log In"
            } else {
                "Continue"
            },
            delete: false,
            connect: false,
        };
        let (proxy, id) = (self.proxy.clone(), ask.id);
        let view = FormWindow::new(
            mtm,
            &spec,
            Box::new(move |act| {
                let _ = proxy.send_event(UserEvent::Host(None, HostEvent::Form(id, act)));
            }),
        );
        view.set_values(&Values::from([(Key::Keep, "yes".to_owned())]));
        view.show_rows(&looks, None);
        tracing::info!(pane = pane.0, "hosts: a server asks the person");
        // A hidden run shows no window.
        if !self.opts.bench_hidden {
            view.show();
        }
        Some(OpenAsk {
            id,
            kind: ask.kind,
            view,
        })
    }

    /// Something happened in the window `id`; `false`: it is not a question's.
    pub(super) fn host_ask_act(&mut self, id: u64, act: Act) -> bool {
        let Some(open) = self.host_ask.as_ref().filter(|a| a.id == id) else {
            return false;
        };
        let answer = match act {
            Act::Changed => {
                open.view.set_error(None, None);
                return true;
            }
            Act::Save => {
                let mut text = open.view.secret();
                let wrong = if text.chars().any(char::is_control) {
                    Some("It must be one line")
                } else if text.is_empty() && open.kind == Kind::Password {
                    Some("Enter the password")
                } else {
                    None
                };
                let secret = Secret::new("", &text);
                wipe(&mut text);
                if let Some(wrong) = wrong {
                    let key = if open.kind == Kind::Code {
                        Key::Code
                    } else {
                        Key::Password
                    };
                    open.view.set_error(Some(wrong), Some(key));
                    return true;
                }
                Some(secret)
            }
            Act::Cancel => None,
            _ => return true,
        };
        let keep = open
            .view
            .values()
            .get(&Key::Keep)
            .is_some_and(|v| !v.is_empty());
        // Where the pane is now: its tab may have moved to another window.
        let at = self.wins.iter().find_map(|(w, win)| {
            let pane = win.host_asks().find(|(_, a)| a.id == id)?.0;
            Some((*w, pane))
        });
        if let Some((window, pane)) = at
            && let Some(w) = self.wins.get_mut(&window)
        {
            w.host_answer(pane, id, answer, keep);
        }
        self.host_ask = None;
        true
    }

    /// `answer TEXT`, `dismiss` and `askshot FILE` of a scripted run.
    #[cfg(feature = "e2e-hooks")]
    pub(super) fn host_ask_step(&mut self, word: &str, arg: &str) {
        let Some(open) = &self.host_ask else {
            tracing::warn!("hosts: nothing is asked");
            return;
        };
        let id = open.id;
        match word {
            "answer" => {
                open.view.fill(Key::Password, arg);
                open.view.fill(Key::Code, arg);
                self.host_ask_act(id, Act::Save);
            }
            "dismiss" => {
                self.host_ask_act(id, Act::Cancel);
            }
            _ => {
                #[cfg(debug_assertions)]
                if let Err(e) = open
                    .view
                    .png()
                    .and_then(|b| std::fs::write(arg, b).map_err(|e| e.to_string()))
                {
                    tracing::warn!("hosts: no picture of the question: {e}");
                }
            }
        }
    }
}
