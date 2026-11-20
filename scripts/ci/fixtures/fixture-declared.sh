# T-CI fixture: would fail; listed in CI_SKIP by the self-test, so it must never run.
: >"$CI_FIXTURE_OUT/declared-ran"
exit 1
