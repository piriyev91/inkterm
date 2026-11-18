# Security policy

## Supported versions

| Version | Supported |
|---|---|
| 0.1.x | yes |
| older | no |

Fixes are released as a new patch version of the latest minor release.

## Reporting a vulnerability

Report vulnerabilities through **GitHub private vulnerability reporting** on this repository:
open the repository's "Security" tab and choose "Report a vulnerability"
(`https://github.com/<GITHUB_USER>/<REPO>/security/advisories/new`). This is the only
reporting channel; please do not open a public issue, pull request or discussion for a
security problem.

Please include:

- the Inkterm version (`inkterm --version`) and the macOS version;
- the smallest input that shows the problem, for example a byte sequence written to the
  terminal (`printf '...'`), a configuration file or a pasted text;
- what happens and what you expected;
- whether the issue needs a non-default setting.

If the problem crashes Inkterm, the panic record in `~/Library/Logs/Inkterm/inkterm.log` helps.
Check it before attaching it: the start of a panic message can contain terminal text.

The report is acknowledged through the advisory; a fix is developed in a private fork of the
advisory and the advisory is published together with the fixed release.

## Scope

Inkterm treats everything a program writes to the terminal as untrusted input. In scope are
problems in Inkterm's own code and in how it uses its dependencies, for example:

- escape sequences that make Inkterm send attacker-controlled bytes back to the shell
  (echo-back through title, DECRQSS, colour or other reports);
- clipboard access through OSC 52 beyond the configured limits, or a read without the
  confirmation;
- pasted or dropped text that escapes bracketed paste or bypasses the paste confirmation;
- links or paths that open, run or reveal something without the user's Cmd+click, or with
  injected arguments;
- image data (kitty graphics, iTerm2 inline images, sixel) that exceeds the configured limits,
  reads files it should not read, or crashes a decoder;
- input that crashes the app, hangs it, or grows memory without bound;
- the local IPC socket: access from another user, or a request that runs a command without the
  confirmation dialog;
- any network connection made by Inkterm;
- file permissions of the log and session files, file descriptors leaked to child processes,
  or terminal content, pasted text or clipboard data written to the log at the default level;
- shell-integration scripts that can be abused by a crafted directory name or prompt.

Out of scope:

- behaviour of programs you run inside Inkterm, and of your shell configuration;
- attacks that need an already compromised user account, root access, or a modified Inkterm
  binary or bundle;
- risks of settings you turn on deliberately and that are documented as such, for example
  `images.kitty_file_transfer = true` or `INKTERM_LOG=trace`;
- Gatekeeper warnings caused by the unnotarized, ad-hoc signed release (documented in
  `README.md`);
- vulnerabilities in third-party crates without an Inkterm-specific impact: please report those
  upstream.

## Audit

The pre-release security audit, with the vulnerability classes of other terminal emulators
mapped to Inkterm's code and tests, is in [`docs/SECURITY-AUDIT.md`](docs/SECURITY-AUDIT.md).
The security requirements themselves are section 8 of [`SPEC.md`](SPEC.md).
