Change review canon-ci-speed (chore), head 61f0d6209, reviewer forca-sandbox-owner (third session).
Read: brief (I1-I6, checks), .github/workflows/test.yml diff (only file outside .canon).
- I1: run 49590504782 (head adb1f4d16; workflow identical to 61f0d6209) leg summaries 1957 + 1986 = 3943 tests run, all passed; 26 ignored untouched; the 4 DuckDB tests are excluded by the same substrings (nextest test(~...)) and still run in leg 2's fresh-HOME step; doc tests and ignored no_network run on leg 1 in the namespace.
- I2: nextest 0.9.152 via taiki-e/install-action pinned to full SHA b5eb9569 (the rust.yml pin); same namespace/user.
- I3: gate, valgrind, start cost on leg 1; DuckDB, callers, 0.50.0, Forgejo on leg 2; each once.
- I4: each leg concatenates its ndjson into leg-N (pid collision avoided), uploads with if-no-files-found error; witness job refuses a missing or empty leg record before the check.
- I5: seeding runs skip nextest/gather/upload (SEED guards) and the witness job (if); record needs witness.
No P0/P1. P3: the witness job restores the offline cache but builds output_witness_coverage itself; fine.
