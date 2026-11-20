# T-CI fixture: hangs with a child; the stage timeout (CI_FIXTURE_TIMEOUT, default 2 s) ends it.
echo "pgid=$$"
sleep 300 &
sleep 300
