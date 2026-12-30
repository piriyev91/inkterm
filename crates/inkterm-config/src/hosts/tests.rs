use super::*;

const FILE_TEXT: &str = r#"# mine
[logins.main]
user = "ink"        # me
domain = "corp.example"
method = "password"
touch_id = true

[logins.ci]
user = "ci"
method = "key"

[gateways.main-pam]
name = "Main PAM"
login = "main"

# the jump server
[[gateways.main-pam.steps]]
address = "jump.example.net"   # rack 4
next = "name"
account = "svc"

[[gateways.main-pam.steps]]
address = "10.0.0.5"
next = "type"

[gateways.jump-eu]
login = "main"
user = "{login}"
[[gateways.jump-eu.steps]]
address = "eu.example.net"
port = 2222
next = "jump"

[gateways.pam]
login = "main"
[[gateways.pam.steps]]
address = "pam.example.net"
next = "name"
account = "root"

# the payments servers
[[hosts]]
id = "app-01"
name = "payments-app-01"
group = "Payments"
address = "10.0.0.11"   # rack 5
through = "main-pam"

[[hosts]]
name = "Edge One"
address = "2001:db8::1"
through = "jump-eu"
login = "ci"

[[hosts]]
address = "build.example.net"
"#;

fn good() -> Hosts {
    let (h, w) = parse(FILE_TEXT, None).expect("good file");
    assert!(w.is_empty(), "{w:?}");
    h
}

/// The one error of `text`: its line and message.
fn error(text: &str) -> (usize, String) {
    let e = parse(text, None).expect_err("must be refused");
    assert_eq!(e.len(), 1, "{e:?}");
    (e[0].line, e[0].message.clone())
}

fn name(account: &str) -> Next {
    Next::Name {
        form: DEFAULT_FORM.into(),
        account: Some(account.into()),
    }
}

fn typed(command: &str) -> Next {
    Next::Type {
        command: command.into(),
        prompt: None,
        password: None,
    }
}

fn jump() -> Next {
    Next::Jump {
        user: DEFAULT_NAME.into(),
    }
}

fn way(steps: &[(&str, Next)]) -> Vec<Step> {
    let step = |(address, next): &(&str, Next)| Step {
        address: (*address).into(),
        port: 22,
        next: next.clone(),
    };
    steps.iter().map(step).collect()
}

#[test]
fn reads_the_file() {
    let h = good();
    let main = h.login("main").unwrap();
    assert_eq!(main.name(), "ink@corp.example");
    assert!(main.touch);
    assert_eq!(h.login("ci").unwrap().method, Method::Key);
    let g = h.gateway("main-pam").unwrap();
    assert_eq!(
        g.steps,
        way(&[
            ("jump.example.net", name("svc")),
            ("10.0.0.5", typed(DEFAULT_COMMAND))
        ])
    );
    assert_eq!((g.user.as_str(), g.word()), (FIRST_NAME, "PAM"));
    assert_eq!(
        [g.step_name(0), g.step_name(1)],
        ["Jump server", "PAM server"]
    );
    let jump = h.gateway("jump-eu").unwrap();
    assert_eq!((jump.name.as_str(), jump.steps[0].port), ("jump-eu", 2222));
    assert_eq!(
        (jump.word(), jump.step_name(0)),
        ("jump", "Jump server".into())
    );
    assert_eq!(h.gateway("pam").unwrap().names_host(), Some(Some("root")));
    assert_eq!(h.hosts[1].id, "edge-one");
    assert_eq!(h.hosts[2].name, "build.example.net");
    assert_eq!(h.users_of("main-pam").count(), 1);
    assert_eq!(h.users_of_login("ci"), ["Edge One"]);
    assert_eq!(h.users_of_login("main").len(), 3);
    assert_eq!(parse("", None).unwrap().0, Hosts::default());
    // The order of the tables in the file does not matter.
    let turned = "[[hosts]]\naddress = \"a\"\nthrough = \"g\"\n[gateways.g]\nlogin = \"l\"\n\
                  command = [\"x\", \"{server}\"]\n[logins.l]\nuser = \"u\"\n";
    assert_eq!(parse(turned, None).unwrap().0.hosts.len(), 1);
}

#[test]
fn refuses_what_ssh_could_read_otherwise() {
    // One key of the login or of the first server is replaced or added.
    let with = |login: (&str, &str), step: (&str, &str)| {
        let table = |head: &str, base: &[(&str, &str)], new: (&str, &str)| {
            let mut out = format!("{head}\n");
            for (k, v) in base {
                out.extend([*k, " = ", if *k == new.0 { new.1 } else { v }, "\n"]);
            }
            if !new.0.is_empty() && !base.iter().any(|(k, _)| *k == new.0) {
                out.extend([new.0, " = ", new.1, "\n"]);
            }
            out
        };
        table("[logins.l]", &[("user", "\"ink\"")], login)
            + "[gateways.g]\nlogin = \"l\"\n"
            + &table(
                "[[gateways.g.steps]]",
                &[
                    ("address", "\"p.example\""),
                    ("next", "\"name\""),
                    ("account", "\"root\""),
                ],
                step,
            )
    };
    let none = ("", "");
    assert!(parse(&with(none, ("port", "2222")), None).is_ok());
    for (login, step, line) in [
        (("user", "\"%r\""), none, 2),
        (("user", "\"a\\\"b\""), none, 2),
        (("domain", "\"a b\""), none, 3),
        (("method", "\"none\""), none, 3),
        (("touch_id", "1"), none, 3),
        (none, ("address", "\"-oProxyCommand=x\""), 6),
        (none, ("address", "\"a\\nProxyCommand x\""), 6),
        (none, ("account", "\"a@b\""), 8),
        (none, ("port", "0"), 9),
        (none, ("port", "70000"), 9),
        (none, ("form", "\"{user}\""), 9),
        (none, ("next", "\"vpn\""), 7),
    ] {
        let text = with(login, step);
        let e = parse(&text, None).expect_err("must be refused");
        assert_eq!(e[0].line, line, "{login:?} {step:?}: {e:?}");
    }
    // Two users in one name.
    let (_, m) = error("[logins.l]\nuser = \"a@b\"\ndomain = \"c\"\n");
    assert!(m.contains("own field"), "{m}");
}

#[test]
fn only_typed_steps_follow_a_name_or_a_typed_one() {
    let t = || typed(DEFAULT_COMMAND);
    for ok in [
        way(&[("a", jump())]),
        way(&[("a", jump()), ("b", jump()), ("c", name("x")), ("d", t())]),
        way(&[("a", name("x"))]),
        way(&[("a", name("x")), ("b", t())]),
        way(&[("a", t())]),
        way(&[("a", jump()), ("b", t()), ("c", t())]),
    ] {
        assert_eq!(check_steps(&ok), Ok(()), "{ok:?}");
    }
    for (bad, at, key) in [
        (vec![], 0, "steps"),
        (
            way(&[
                ("a", jump()),
                ("b", jump()),
                ("c", jump()),
                ("d", jump()),
                ("e", jump()),
            ]),
            0,
            "steps",
        ),
        (way(&[("a", name("x")), ("b", jump())]), 1, "next"),
        (way(&[("a", name("x")), ("b", name("x"))]), 1, "next"),
        (way(&[("a", t()), ("b", jump())]), 1, "next"),
        (way(&[("a", t()), ("b", name("x"))]), 1, "next"),
        (way(&[("a", jump()), ("A", jump())]), 1, "address"),
        (
            way(&[
                (
                    "a",
                    Next::Name {
                        form: DEFAULT_FORM.into(),
                        account: None,
                    },
                ),
                ("b", t()),
            ]),
            0,
            "account",
        ),
    ] {
        let (i, p) = check_steps(&bad).unwrap_err();
        assert_eq!((i, p.key), (at, key), "{bad:?}");
    }
}

#[test]
fn commands_that_may_be_typed() {
    for ok in [
        "ssh {login}@{server}",
        "ssh -p {port} {user}@{server}",
        "{server}",
    ] {
        assert!(valid_command(ok), "{ok}");
    }
    for bad in [
        "ssh",
        "ssh {server}\nrm -rf /",
        "ssh {server}\r",
        "ssh {server} \u{1b}[A",
        "ssh {x}@{server}",
        "ssh {server",
        "ssh {server} \u{e9}",
    ] {
        assert!(!valid_command(bad), "{bad:?}");
    }
}

#[test]
fn a_host_must_fit_its_gateway() {
    let with = |host: &str| format!("{FILE_TEXT}\n[[hosts]]\nid = \"x\"\n{host}");
    for (host, part) in [
        ("address = \"a\"\nthrough = \"none\"", "no gateway"),
        ("address = \"a\"\nlogin = \"none\"", "no login"),
        ("address = \"a\"\nthrough = \"pam\"\nport = 2222", "{port}"),
        (
            "address = \"a\"\nthrough = \"pam\"\nlogin = \"ci\"",
            "itself",
        ),
        (
            "address = \"EU.example.net\"\nthrough = \"jump-eu\"",
            "own way",
        ),
        ("address = \"\"", "host name"),
    ] {
        let (_, m) = error(&with(host));
        assert!(m.contains(part), "{host}: {m}");
    }
    for ok in [
        "address = \"a\"\nthrough = \"main-pam\"\nport = 2222\nlogin = \"ci\"",
        "address = \"a\"\nthrough = \"pam\"\naccount = \"oracle\"",
    ] {
        assert!(parse(&with(ok), None).is_ok(), "{ok}");
    }
    let (_, m) = error(&with(
        "address = \"a\"\n[[hosts]]\nid = \"x\"\naddress = \"b\"",
    ));
    assert!(m.contains("two hosts"), "{m}");
}

#[test]
fn an_unknown_key_is_a_warning() {
    let (_, w) = parse("colour = 1\n[[hosts]]\naddress = \"a\"\ncolor = 2\n", None).unwrap();
    assert_eq!(w.iter().map(|d| d.line).collect::<Vec<_>>(), [1, 4]);
}

#[test]
fn an_own_command() {
    let text = |c: &str| {
        format!(
            "[logins.l]\nuser = \"ink\"\n[gateways.v]\nlogin = \"l\"\ncommand = {c}\n\
             [[hosts]]\naddress = \"db\"\nport = 5\nthrough = \"v\"\n"
        )
    };
    let ok = text(r#"["tsh", "ssh", "--port={port}", "{login}@{server}"]"#);
    let g = &parse(&ok, None).unwrap().0.gateways[0];
    assert_eq!((g.command.len(), g.word()), (4, "cmd"));
    for bad in [
        "[]",
        "\"tsh\"",
        r#"["{server}"]"#,
        r#"["tsh"]"#,
        r#"["tsh", "{x}{server}"]"#,
    ] {
        assert!(parse(&text(bad), None).is_err(), "{bad}");
    }
}

#[test]
fn the_rules_of_the_helper() {
    let table = include_str!("../../../inkterm-askpass/tests/data/names.txt");
    let mut seen = 0;
    for line in table.lines().filter(|l| !l.starts_with('#')) {
        let mut it = line.splitn(3, ' ');
        let (kind, yes, value) = (it.next().unwrap(), it.next().unwrap(), it.next().unwrap());
        let got = match kind {
            "host" => valid_host(value),
            "user" => valid_user(value),
            "form" => valid_form(value),
            _ => panic!("{line}"),
        };
        assert_eq!(got, yes == "yes", "{line}");
        seen += 1;
    }
    assert!(seen > 25);
}

#[test]
fn filling_a_form() {
    let login = |user: &str, domain: Option<&str>| Login {
        id: "l".into(),
        user: user.into(),
        domain: domain.map(str::to_owned),
        method: Method::Password,
        touch: true,
    };
    let ink = login("ink", Some("corp.example"));
    let t = Tokens {
        login: &ink,
        account: "root",
        server: "10.0.0.11",
        port: 2222,
    };
    assert_eq!(fill(DEFAULT_FORM, t).unwrap(), "ink@root@10.0.0.11");
    assert_eq!(
        fill("{login}+{server}#{port}", t).unwrap(),
        "ink@corp.example+10.0.0.11#2222"
    );
    assert_eq!(fill("{domain}\\{user}", t).unwrap(), "corp.example\\ink");
    assert_eq!(fill("{x}", t), None);
    assert_eq!(
        fill_command(DEFAULT_COMMAND, t).unwrap(),
        "ssh -p 2222 ink@corp.example@10.0.0.11"
    );
    assert_eq!(
        fill_command("ssh {user}@{server}:{port}", t).unwrap(),
        "ssh ink@10.0.0.11:2222"
    );
    assert_eq!(fill_command("{server}", t).unwrap(), "10.0.0.11");
    // What a shell could read stands in quotes.
    let odd = login("CORP\\in$k", None);
    let t = Tokens {
        login: &odd,
        port: 22,
        ..t
    };
    assert_eq!(
        fill_command(DEFAULT_COMMAND, t).unwrap(),
        "ssh 'CORP\\in$k'@10.0.0.11"
    );
}

#[test]
fn an_edit_keeps_everything_else() {
    let mut h = good();
    // Unchanged entries stay as they are, down to the last byte.
    for g in &h.gateways {
        if g.name != g.id {
            assert_eq!(set_gateway(FILE_TEXT, g).unwrap(), FILE_TEXT);
        }
    }
    assert_eq!(set_login(FILE_TEXT, &h.logins[0]).unwrap(), FILE_TEXT);
    let host = h.hosts[0].clone();
    assert_eq!(set_host(FILE_TEXT, &host).unwrap(), FILE_TEXT);
    let mut changed = host;
    changed.address = "10.0.0.99".into();
    let text = set_host(FILE_TEXT, &changed).unwrap();
    assert_eq!(text, FILE_TEXT.replace("10.0.0.11", "10.0.0.99"));
    h.hosts[0] = changed;
    assert_eq!(parse(&text, None).unwrap().0, h);

    let mut pam = h.gateways[0].clone();
    pam.name = "PAM \"new\"\\".into();
    pam.steps[1].next = jump();
    pam.steps.swap(0, 1);
    let text = set_gateway(&text, &pam).unwrap();
    assert!(text.contains("# the jump server") && text.contains("# rack 5"));
    h.gateways[0] = pam;
    assert_eq!(parse(&text, None).unwrap().0, h);
    // Fewer servers, then a command instead of them.
    h.gateways[0].steps.truncate(1);
    let text = set_gateway(&text, &h.gateways[0]).unwrap();
    assert_eq!(parse(&text, None).unwrap().0, h);
    h.gateways[0].steps.clear();
    h.gateways[0].command = vec!["tsh".into(), "{server}".into()];
    let text = set_gateway(&text, &h.gateways[0]).unwrap();
    assert_eq!(parse(&text, None).unwrap().0, h);
}

#[test]
fn a_new_file_and_removals() {
    let list = good();
    let mut text = String::new();
    // As the forms do it: a login, what uses it, one more login.
    text = set_login(&text, &list.logins[0]).unwrap();
    for g in &list.gateways {
        text = set_gateway(&text, g).unwrap();
    }
    text = set_login(&text, &list.logins[1]).unwrap();
    for h in &list.hosts {
        text = set_host(&text, h).unwrap();
    }
    assert!(text.starts_with("# Logins, gateways and hosts"), "{text}");
    assert_eq!(parse(&text, None).unwrap().0, list, "{text}");
    let text = remove_host(FILE_TEXT, "edge-one").unwrap();
    let text = remove_gateway(&text, "jump-eu").unwrap();
    let text = remove_login(&text, "ci").unwrap();
    let (left, _) = parse(&text, None).unwrap();
    assert_eq!(
        (left.logins.len(), left.gateways.len(), left.hosts.len()),
        (1, 2, 2)
    );
    assert!(text.contains("# mine") && text.contains("# rack 5"));
}

#[test]
fn ids() {
    assert_eq!(slug("Payments / App 01 "), "payments-app-01");
    assert_eq!(slug("---"), "host");
    let taken: BTreeSet<String> = ["a".to_owned(), "a-2".to_owned()].into();
    assert_eq!(free_id("A", &taken), "a-3");
    assert_eq!(free_id("b", &taken), "b");
    let long = "x".repeat(200);
    let taken: BTreeSet<String> = [slug(&long)].into();
    assert!(valid_id(&free_id(&long, &taken)));
}
