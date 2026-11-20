# T-CI fixture: leaves a recognisable entry and an unrelated file in TMPDIR (exit 0).
mkdir "${TMPDIR}ik-leak-probe"
: >"${TMPDIR}other-file"
echo "left entries in $TMPDIR"
