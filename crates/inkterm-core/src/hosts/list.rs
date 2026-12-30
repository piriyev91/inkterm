//! The rows of the three sections and the search (FR-HOST-1).

use inkterm_config::hosts::{Gateway, Host, Hosts};

/// One row, in the order it is shown. An index is a place in [`Hosts`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// The title of the hosts, with the `+` of a new one.
    HostsTitle,
    /// The search field.
    Search,
    /// The name of a group.
    Group(String),
    /// A host.
    Host(usize),
    /// The search found nothing.
    NoMatch,
    /// The title of the gateways, with the `+` of a new one.
    GatewaysTitle,
    /// A gateway.
    Gateway(usize),
    /// The title of the logins, with the `+` of a new one.
    LoginsTitle,
    /// A login.
    Login(usize),
}

/// The rows for the search text `query`; none at all without any entry (D429).
#[must_use]
pub fn rows(list: &Hosts, query: &str) -> Vec<Row> {
    if list.is_empty() {
        return Vec::new();
    }
    let mut out = vec![Row::HostsTitle];
    if !list.hosts.is_empty() {
        out.push(Row::Search);
    }
    let found = matches(list, query);
    if found.is_empty() && !list.hosts.is_empty() {
        out.push(Row::NoMatch);
    }
    let mut group = None;
    for i in found {
        let g = list.hosts[i].group.as_deref();
        if g != group {
            out.extend(g.map(|g| Row::Group(g.to_owned())));
            group = g;
        }
        out.push(Row::Host(i));
    }
    out.push(Row::GatewaysTitle);
    out.extend((0..list.gateways.len()).map(Row::Gateway));
    out.push(Row::LoginsTitle);
    out.extend((0..list.logins.len()).map(Row::Login));
    out
}

/// The hosts that fit `query`, in the order they are shown: without a group first, then group by
/// group as they first come in the file. Every word must be in the name, address or group.
#[must_use]
pub fn matches(list: &Hosts, query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let fits = |h: &Host| {
        let text = format!(
            "{}\n{}\n{}",
            h.name,
            h.address,
            h.group.as_deref().unwrap_or_default()
        )
        .to_lowercase();
        words.iter().all(|w| text.contains(w))
    };
    let mut groups: Vec<Option<&str>> = vec![None];
    for h in &list.hosts {
        if !groups.contains(&h.group.as_deref()) {
            groups.push(h.group.as_deref());
        }
    }
    let place = |i: &usize| {
        groups
            .iter()
            .position(|g| *g == list.hosts[*i].group.as_deref())
    };
    let mut out: Vec<usize> = (0..list.hosts.len())
        .filter(|i| fits(&list.hosts[*i]))
        .collect();
    out.sort_by_key(place);
    out
}

/// The word on the chip of a host.
#[must_use]
pub fn chip(list: &Hosts, host: &Host) -> &'static str {
    list.through(host).map_or("direct", Gateway::word)
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_config::hosts::parse;

    fn list() -> Hosts {
        parse(
            r#"
[logins.main]
user = "ink"
[gateways.pam]
login = "main"
[[gateways.pam.steps]]
address = "pam.example"
next = "name"
account = "root"
[[hosts]]
name = "app-01"
group = "Payments"
address = "10.0.0.11"
through = "pam"
[[hosts]]
name = "build"
address = "build.example"
[[hosts]]
name = "db-01"
group = "Data"
address = "10.0.1.11"
through = "pam"
[[hosts]]
name = "app-02"
group = "Payments"
address = "10.0.0.12"
through = "pam"
"#,
            None,
        )
        .unwrap()
        .0
    }

    #[test]
    fn groups_in_the_order_of_the_file() {
        use Row::*;
        assert_eq!(
            rows(&list(), ""),
            [
                HostsTitle,
                Search,
                Host(1),
                Group("Payments".into()),
                Host(0),
                Host(3),
                Group("Data".into()),
                Host(2),
                GatewaysTitle,
                Gateway(0),
                LoginsTitle,
                Login(0),
            ]
        );
        assert!(rows(&Hosts::default(), "x").is_empty());
    }

    #[test]
    fn search() {
        let l = list();
        assert_eq!(matches(&l, "APP"), [0, 3]);
        assert_eq!(matches(&l, "10.0 pay 12"), [3]);
        assert_eq!(matches(&l, "  "), [1, 0, 3, 2]);
        assert_eq!(
            rows(&l, "zzz"),
            [
                Row::HostsTitle,
                Row::Search,
                Row::NoMatch,
                Row::GatewaysTitle,
                Row::Gateway(0),
                Row::LoginsTitle,
                Row::Login(0)
            ]
        );
    }

    #[test]
    fn chips() {
        let l = list();
        assert_eq!(
            (chip(&l, &l.hosts[0]), chip(&l, &l.hosts[1])),
            ("PAM", "direct")
        );
    }
}
