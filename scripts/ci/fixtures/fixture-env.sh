# T-CI fixture: asserts the isolation of D252 from the inside.
rc=0
bad() { echo "fixture-env: FAIL $*"; rc=1; }
env | sort
case "$HOME" in /tmp/ikci.*) ;; *) bad "HOME=$HOME" ;; esac
case "$TMPDIR" in /tmp/ikci.*) ;; *) bad "TMPDIR=$TMPDIR" ;; esac
[ "$PATH" = "$CI_FIXTURE_PATH" ] || bad "PATH=$PATH"
case "$PATH" in *rustup* | *.cargo/bin*) bad "rustup or .cargo/bin on PATH" ;; esac
[ "${CARGO_NET_OFFLINE:-}" = true ] || bad "CARGO_NET_OFFLINE"
for v in http_proxy https_proxy HTTP_PROXY HTTPS_PROXY ALL_PROXY; do
    eval "val=\${$v:-}"
    [ "$val" = "http://127.0.0.1:9" ] || bad "$v=$val"
done
[ ! -t 0 ] || bad "stdin is a terminal"
IFS= read -r line && bad "stdin gave data: $line"
[ -z "${SSH_AUTH_SOCK+x}" ] || bad "SSH_AUTH_SOCK is set"
allowed=" PATH HOME XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME XDG_CACHE_HOME TMPDIR CARGO_HOME RUSTUP_HOME CARGO_NET_OFFLINE CARGO_TERM_COLOR http_proxy https_proxy HTTP_PROXY HTTPS_PROXY ALL_PROXY USER LOGNAME LANG RUST_BACKTRACE INKTERM_SKIP_PIXEL_GOLDENS RUSTUP_TOOLCHAIN CI_FIXTURE_PATH CI_FIXTURE_OUT PWD OLDPWD SHLVL _ "
for v in $(env | sed 's/=.*//'); do
    case "$allowed" in *" $v "*) ;; *) bad "unexpected variable $v" ;; esac
done
[ "$rc" = 0 ] && echo "fixture-env: ok"
exit "$rc"
