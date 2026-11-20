# T-CI fixture: the stage ends on a signal.
echo "about to crash"
kill -SEGV $$
sleep 5
