use super::*;

const FILE_TEXT: &str = r#"# mine
[gateways.pam]
name = "PAM"
kind = "pam"        # the bank's
address = "pam.example.net"
user = "ink"
login = "password"
account = "root"

[gateways.jump-eu]
kind = "jump"
address = "jump.example.net"
port = 2222
user = "ink"
login = "key"

# the payments servers
[[hosts]]
id = "app-01"
name = "payments-app-01"
group = "Payments"
address = "10.0.0.11"   # rack 4
through = "pam"

[[hosts]]
name = "Edge One"
address = "2001:db8::1"
through = "jump-eu"

[[hosts]]
address = "build.example.net"
user = "ci"
login = "password"
touch_id = false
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

#[test]
fn reads_the_file() {
    let h = good();
    assert_eq!(h.gateways.len(), 2);
    let pam = h.gateway("pam").unwrap();
    assert_eq!(pam.form.as_deref(), Some(DEFAULT_FORM));
    assert!(pam.touch);
    assert_eq!(pam.port, 22);
    let jump = h.gateway("jump-eu").unwrap();
    assert_eq!(
        (jump.name.as_str(), jump.port, jump.login),
        ("jump-eu", 2222, Login::Key)
    );
    assert_eq!(h.hosts[0].login, HostLogin::Gateway);
    assert_eq!(h.hosts[1].id, "edge-one");
    assert_eq!(h.hosts[2].name, "build.example.net");
    assert_eq!(
        h.hosts[2].login,
        HostLogin::Own {
            user: Some("ci".into()),
            login: Login::Password,
            touch: false
        }
    );
    assert_eq!(h.users_of("pam").count(), 1);
    assert_eq!(parse("", None).unwrap().0, Hosts::default());
}

#[test]
fn refuses_what_ssh_could_read_otherwise() {
    let gw = |k: &str, v: &str| {
        let base = [
            ("kind", "\"pam\""),
            ("address", "\"p.example\""),
            ("user", "\"ink\""),
            ("account", "\"root\""),
        ];
        let mut out = "[gateways.g]\n".to_owned();
        for (key, val) in base {
            let val = if key == k { v } else { val };
            out += &[key, " = ", val, "\n"].concat();
        }
        if !base.iter().any(|(key, _)| *key == k) {
            out += &[k, " = ", v, "\n"].concat();
        }
        out
    };
    assert!(parse(&gw("port", "2222"), None).is_ok());
    for (k, v, line) in [
        ("address", "\"-oProxyCommand=x\"", 3),
        ("address", "\"a b\"", 3),
        ("address", "\"a\\nProxyCommand x\"", 3),
        ("user", "\"%r\"", 4),
        ("user", "\"a\\\"b\"", 4),
        ("account", "\"a@b\"", 5),
        ("port", "0", 6),
        ("port", "70000", 6),
        ("form", "\"{user}\"", 6),
        ("kind", "\"vpn\"", 2),
        ("login", "\"none\"", 6),
        ("name", "\"\"", 6),
        ("touch_id", "1", 6),
    ] {
        assert_eq!(error(&gw(k, v)).0, line, "{k} = {v}");
    }
}

#[test]
fn a_host_must_fit_its_gateway() {
    let with = |host: &str| format!("{FILE_TEXT}\n[[hosts]]\nid = \"x\"\n{host}");
    for (host, part) in [
        ("address = \"a\"\nthrough = \"none\"", "no gateway"),
        ("address = \"a\"\nthrough = \"pam\"\nport = 2222", "{port}"),
        ("address = \"a\"\nthrough = \"pam\"\nuser = \"b\"", "itself"),
        (
            "address = \"jump.example.net\"\nthrough = \"jump-eu\"",
            "own gateway",
        ),
        ("address = \"a\"\nlogin = \"password\"", "needs the user"),
        ("address = \"\"", "host name"),
    ] {
        let (_, m) = error(&with(host));
        assert!(m.contains(part), "{host}: {m}");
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
            "[gateways.v]\nkind = \"command\"\nuser = \"ink\"\ncommand = {c}\n[[hosts]]\naddress = \"db\"\nport = 5\nthrough = \"v\"\n"
        )
    };
    let ok = text(r#"["tsh", "ssh", "--port={port}", "{user}@{server}"]"#);
    assert_eq!(parse(&ok, None).unwrap().0.gateways[0].command.len(), 4);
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
    let t = Tokens {
        user: "ink",
        account: "root",
        server: "10.0.0.11",
        port: 2222,
    };
    assert_eq!(fill(DEFAULT_FORM, t).unwrap(), "ink@root@10.0.0.11");
    assert_eq!(
        fill("{user}+{server}#{port}", t).unwrap(),
        "ink+10.0.0.11#2222"
    );
    assert_eq!(fill("{x}", t), None);
}

#[test]
fn an_edit_keeps_everything_else() {
    let mut h = good();
    // Unchanged entries: only the defaults that were left out are written.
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
    let text = set_gateway(&text, &pam).unwrap();
    assert!(text.contains("# the bank's") && text.contains("# rack 4"));
    h.gateways[0] = pam;
    assert_eq!(parse(&text, None).unwrap().0, h);
}

#[test]
fn a_new_file_and_removals() {
    let list = good();
    let mut text = String::new();
    for g in &list.gateways {
        text = set_gateway(&text, g).unwrap();
    }
    for h in &list.hosts {
        text = set_host(&text, h).unwrap();
    }
    assert!(text.starts_with("# Hosts and gateways"));
    assert_eq!(parse(&text, None).unwrap().0, list);
    let text = remove_host(FILE_TEXT, "edge-one").unwrap();
    let text = remove_gateway(&text, "jump-eu").unwrap();
    let (left, _) = parse(&text, None).unwrap();
    assert_eq!((left.gateways.len(), left.hosts.len()), (1, 2));
    assert!(text.contains("# mine") && text.contains("# rack 4"));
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
