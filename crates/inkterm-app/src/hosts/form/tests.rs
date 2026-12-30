use super::*;

const LIST: &str = r#"
[logins.main]
user = "ink"
domain = "corp.example"
touch_id = true

[gateways.both]
name = "Main PAM"
login = "main"
[[gateways.both.steps]]
address = "jump.example.net"
next = "name"
account = "svc"
[[gateways.both.steps]]
address = "10.0.0.5"
next = "type"
prompt = "$ "

[gateways.pam]
login = "main"
[[gateways.pam.steps]]
address = "pam.example.net"
next = "name"
account = "root"

[[hosts]]
name = "app-01"
address = "10.0.0.11"
through = "both"

[[hosts]]
name = "edge"
address = "edge.example"
"#;

fn list() -> Hosts {
    hosts::parse(LIST, None).unwrap().0
}

fn form(kind: Kind, id: Option<&str>) -> (Hosts, Form, Values) {
    let list = list();
    let mut form = Form::new(&list, kind, id, vec!["prod".into()]).unwrap();
    let mut v = form.values(&list);
    form.settle(&mut v);
    (list, form, v)
}

fn set(form: &mut Form, v: &mut Values, k: Key, s: &str) {
    v.insert(k, s.into());
    form.settle(v);
}

fn orders(j: &Job) -> Vec<String> {
    j.orders
        .iter()
        .map(|o| match o {
            Order::Set(i, _) => format!("set {i}"),
            Order::Has(i) => format!("has {i}"),
            Order::Delete(i) => format!("delete {i}"),
            Order::Touch(i, on) => format!("touch {i} {on}"),
        })
        .collect()
}

/// The file after `j`, read again.
fn after(j: &Job) -> Hosts {
    hosts::parse(&j.apply(LIST).unwrap(), None).unwrap().0
}

fn key<T: std::fmt::Debug>(r: Result<T, Wrong>) -> Key {
    r.unwrap_err().0.unwrap()
}

#[test]
fn an_unchanged_entry_saves_the_same_and_asks_the_helper_nothing() {
    for (id, kind) in [
        ("main", Kind::Login),
        ("both", Kind::Gateway),
        ("pam", Kind::Gateway),
        ("app-01", Kind::Host),
        ("edge", Kind::Host),
    ] {
        let (list, form, v) = form(kind, Some(id));
        let j = form.save(&list, &v, "").unwrap();
        assert_eq!(orders(&j), Vec::<String>::new(), "{id}");
        assert_eq!(after(&j), list, "{id}");
    }
}

#[test]
fn a_login() {
    let (list, mut f, mut v) = form(Kind::Login, None);
    assert_eq!(key(f.save(&list, &v, "x")), Key::User);
    set(&mut f, &mut v, Key::User, " eve ");
    assert_eq!(key(f.save(&list, &v, "")), Key::Password);
    let j = f.save(&list, &v, "x").unwrap();
    assert_eq!(orders(&j), ["set login-eve"]);
    assert_eq!(j.fresh.as_deref(), Some("login-eve"));
    assert_eq!(after(&j).login("eve").unwrap().domain, None);
    set(&mut f, &mut v, Key::Method, "key");
    assert!(!f.look(&list, &v, Key::Password).on);
    assert!(f.save(&list, &v, "").unwrap().orders.is_empty());

    let (list, mut f, mut v) = form(Kind::Login, Some("main"));
    assert!(f.summary(&list, &v).unwrap().contains("Main PAM"));
    set(&mut f, &mut v, Key::Touch, "no");
    let j = f.save(&list, &v, "").unwrap();
    assert_eq!(orders(&j), ["touch login-main false"]);
    set(&mut f, &mut v, Key::Domain, "other.example");
    assert_eq!(key(f.save(&list, &v, "")), Key::Password);
    set(&mut f, &mut v, Key::Method, "key");
    let j = f.save(&list, &v, "").unwrap();
    assert_eq!(orders(&j), ["delete login-main"]);
}

#[test]
fn the_ready_ways() {
    let (list, mut f, mut v) = form(Kind::Gateway, None);
    assert!(is(&v, Key::Way, "jump") && is(&v, Key::Login, "main"));
    set(&mut f, &mut v, Key::At(0), "one.example");
    set(&mut f, &mut v, Key::Way, "both");
    assert_eq!((f.steps, text(&v, Key::At(0))), (2, "one.example".into()));
    assert!(is(&v, Key::Next(0), "name") && is(&v, Key::Next(1), "type"));
    set(&mut f, &mut v, Key::At(1), "two.example");
    // The PAM is the last one, and comes back as the last one.
    set(&mut f, &mut v, Key::Way, "pam");
    assert_eq!((f.steps, text(&v, Key::At(0))), (1, "two.example".into()));
    set(&mut f, &mut v, Key::Way, "both");
    assert_eq!((f.steps, text(&v, Key::At(1))), (2, "two.example".into()));
    assert_eq!(text(&v, Key::At(0)), "");
    set(&mut f, &mut v, Key::Way, "command");
    assert!(f.look(&list, &v, Key::Command).on && !f.look(&list, &v, Key::At(0)).on);
    assert!(!f.look(&list, &v, Key::Add).on);
    set(&mut f, &mut v, Key::Way, "jump");
    assert_eq!(f.steps, 1);
}

#[test]
fn servers_are_added_and_removed() {
    let (list, mut f, mut v) = form(Kind::Gateway, Some("both"));
    for _ in 0..9 {
        f.press(Key::Add, &mut v);
        f.settle(&mut v);
    }
    assert_eq!(f.steps, LAST);
    assert!(!f.look(&list, &v, Key::Add).on);
    assert!(is(&v, Key::Next(3), "type"));
    // Only a typed command behind a login name.
    set(&mut f, &mut v, Key::Next(1), "jump");
    assert!(is(&v, Key::Next(1), "type"));
    f.press(Key::Card(0), &mut v);
    f.press(Key::Card(1), &mut v);
    f.press(Key::Card(1), &mut v);
    f.settle(&mut v);
    assert_eq!((f.steps, text(&v, Key::At(0))), (1, "10.0.0.5".into()));
    f.press(Key::Card(0), &mut v);
    assert_eq!(f.steps, 1, "one stays");
    let Edit::SetGateway(g) = &f.save(&list, &v, "").unwrap().edits[0] else {
        panic!()
    };
    let Next::Type { prompt, .. } = &g.steps[0].next else {
        panic!("{g:?}")
    };
    assert_eq!(prompt.as_deref(), Some("$ "), "what only the file has");
}

#[test]
fn a_new_gateway_with_a_new_login() {
    let (list, mut f, mut v) = form(Kind::Gateway, None);
    set(&mut f, &mut v, Key::Way, "both");
    assert_eq!(key(f.save(&list, &v, "")), Key::Name);
    set(&mut f, &mut v, Key::Name, "New");
    assert_eq!(key(f.save(&list, &v, "")), Key::At(0));
    set(&mut f, &mut v, Key::At(0), "j.example");
    set(&mut f, &mut v, Key::At(1), "p.example");
    let e = key(f.save(&list, &v, ""));
    assert_eq!(e, Key::Account(1), "it stands on the PAM's card");
    assert!(f.look(&list, &v, e).on);
    set(&mut f, &mut v, Key::Account(1), "svc");
    assert_eq!(
        f.look(&list, &v, Key::Fold(0)).note.unwrap(),
        "ssh ink@svc@p.example@j.example"
    );
    assert!(!f.look(&list, &v, Key::User).on);
    set(&mut f, &mut v, Key::Login, NEW);
    assert!(f.look(&list, &v, Key::User).on);
    set(&mut f, &mut v, Key::User, "eve");
    let j = f.save(&list, &v, "x").unwrap();
    assert_eq!(orders(&j), ["set login-eve"]);
    let now = after(&j);
    assert_eq!(now.gateway("new").unwrap().login, "eve");
    assert_eq!(now.logins.len(), 2);
}

#[test]
fn a_problem_in_a_fold_opens_it() {
    let (list, mut f, mut v) = form(Kind::Gateway, Some("both"));
    set(&mut f, &mut v, Key::Typed(1), "ssh");
    let k = key(f.save(&list, &v, ""));
    assert_eq!(k, Key::Typed(1));
    assert!(!f.look(&list, &v, k).on);
    f.reveal(k);
    assert!(f.look(&list, &v, k).on);
    set(&mut f, &mut v, Key::Port(0), "ssh");
    assert_eq!(key(f.save(&list, &v, "")), Key::Port(0));
}

#[test]
fn a_gateway_must_still_fit_its_hosts() {
    let (list, mut f, mut v) = form(Kind::Gateway, Some("both"));
    set(&mut f, &mut v, Key::At(1), "10.0.0.11");
    let (k, text) = f.save(&list, &v, "").unwrap_err();
    assert!(k.is_none() && text.contains("app-01"), "{text}");
}

#[test]
fn a_host() {
    let (list, mut f, mut v) = form(Kind::Host, None);
    assert_eq!(text(&v, Key::Through), "both");
    assert_eq!(key(f.save(&list, &v, "")), Key::Address);
    set(&mut f, &mut v, Key::Address, "Db.example");
    let way = f.summary(&list, &v).unwrap();
    assert_eq!(way.lines().count(), 3, "{way}");
    assert!(way.ends_with("3  Db.example: ink@corp.example"), "{way}");
    let look = f.look(&list, &v, Key::Login);
    assert_eq!(
        look.text.as_deref(),
        Some("From the gateway: ink@corp.example")
    );
    let j = f.save(&list, &v, "").unwrap();
    assert_eq!(j.host(), Some("db-example"));
    // Without a name it is called by its address, also when that changes.
    let saved = after(&j);
    let mut edit = Form::new(&saved, Kind::Host, Some("db-example"), Vec::new()).unwrap();
    let mut old = edit.values(&saved);
    assert_eq!(text(&old, Key::Name), "");
    set(&mut edit, &mut old, Key::Address, "db2.example");
    let text = j.apply(LIST).unwrap();
    let text = edit.save(&saved, &old, "").unwrap().apply(&text).unwrap();
    let moved = hosts::parse(&text, None).unwrap().0;
    assert_eq!(moved.host("db-example").unwrap().name, "db2.example");
    // Behind a PAM that logs in by itself there is an account, not a login.
    set(&mut f, &mut v, Key::Through, "pam");
    assert!(!f.look(&list, &v, Key::Login).on);
    let look = f.look(&list, &v, Key::HostAccount);
    assert!(look.on && look.hint.ends_with("root"));
    // Direct, with a login that is written here.
    set(&mut f, &mut v, Key::Through, "");
    let look = f.look(&list, &v, Key::Login);
    assert_eq!(look.text.as_deref(), Some("Your ssh settings"));
    assert!(f.save(&list, &v, "").unwrap().orders.is_empty());
    set(&mut f, &mut v, Key::Login, NEW);
    set(&mut f, &mut v, Key::User, "ink");
    assert_eq!(key(f.save(&list, &v, "")), Key::Password);
    let j = f.save(&list, &v, "x").unwrap();
    let now = after(&j);
    let h = now.host("db-example").unwrap();
    let login = h.login.as_deref().unwrap();
    assert_eq!(now.login(login).unwrap().user, "ink");
    assert_eq!(orders(&j), [format!("set login-{login}")]);
    set(&mut f, &mut v, Key::HostPort, "0");
    assert_eq!(key(f.save(&list, &v, "x")), Key::HostPort);
}

#[test]
fn an_entry_in_use_is_not_deleted() {
    let (list, login, _) = form(Kind::Login, Some("main"));
    assert!(
        login
            .delete_question(&list)
            .unwrap_err()
            .contains("Main PAM")
    );
    assert_eq!(orders(&login.delete().unwrap()), ["delete login-main"]);
    let (list, gateway, _) = form(Kind::Gateway, Some("both"));
    let why = gateway.delete_question(&list).unwrap_err();
    assert!(why.contains("app-01"), "{why}");
    let (list, host, _) = form(Kind::Host, Some("app-01"));
    assert!(host.delete_question(&list).unwrap().contains("app-01"));
    let left = after(&host.delete().unwrap());
    assert!(gateway.delete_question(&left).is_ok());
    let (_, new, _) = form(Kind::Host, None);
    assert!(new.delete().is_none());
}

#[test]
fn a_command_line_reads_back() {
    for line in ["tsh ssh {login}@{server}", "x 'a b' \"it's\"", "x '' \"'\""] {
        let args = split_args(line).unwrap();
        assert_eq!(split_args(&join_args(&args)).unwrap(), args, "{line}");
    }
    assert_eq!(split_args("x 'a b' c").unwrap(), ["x", "a b", "c"]);
    assert!(split_args("x 'a").is_none());
    let (list, mut f, mut v) = form(Kind::Gateway, None);
    set(&mut f, &mut v, Key::Way, "command");
    set(&mut f, &mut v, Key::Name, "T");
    assert_eq!(key(f.save(&list, &v, "")), Key::Command);
    set(&mut f, &mut v, Key::Command, "tsh ssh '{server}");
    assert_eq!(key(f.save(&list, &v, "")), Key::Command);
    set(&mut f, &mut v, Key::Command, "tsh ssh {login}@{server}");
    let now = after(&f.save(&list, &v, "").unwrap());
    assert!(now.gateway("t").unwrap().is_command());
}
