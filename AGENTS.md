# SP-1 agent notes

## CI — ci-gate poller, not GitHub Actions

The GitHub account is billing-locked — Actions jobs never start ("account is
locked due to a billing issue"). The `.github/workflows/release.yml` exists as
documentation of the intended pipeline but is UNVERIFIED — it has never run.

Real CI is the owner's `repo-ci-runner` poller on the mini (192.168.1.104,
`ssh mini`):

- conf: `~/.config/repo-ci/sp1.conf` — polls origin/phase-4-voices-and-machines
  head + open PR heads, gates each SHA in a detached worktree, posts commit
  statuses as `sp1/ci-gate`
- gate: `~/.config/repo-ci/gates/sp1.sh` — builds all 19 plugins linux +
  windows-cross, artifact counts, clap-validator conformance, sp1-dsp tests
- shared target caches: `~/.cache/repo-ci/sp1-target{,-win}` — cold gate is
  15+ min, warm much less
- logs: `~/.cache/repo-ci/sp1/logs/`

## Build facts (hard-won)

- xtask bundler writes all platforms into `<target-dir>/bundled` — separate
  CARGO_TARGET_DIR per platform/arch or they clobber each other
- windows cross-build needs REAL mingw (`x86_64-w64-mingw32-gcc`), not zig —
  the zig wrapper rejects the `.def` argument form. Never re-add the linker
  hardwire to `.cargo/config.toml`
- macOS universal: `cargo xtask bundle-universal` — the toolchain lipos
  itself; the manual per-arch merge dance was reinventing a built-in
- 19 fx crates list: crushdepth shard bulkhead lathe turbine anvil pendulum
  gearshift caliper mastering slam vt5 nvelope emtplate forge gauge foundry
  smithy micrometer

## Device

- Bootloader: hold Track1+Track4 WHILE connecting USB-C, hold until Track1
  LED lights. Enumerates as cu.usbmodemF63059* — 60s window.
- flash_sp1.sh handles both live-app and already-in-bootloader cases.
- REPL probes with Ctrl-C KILL the running player app — the device then
  looks "off" (no LEDs/buttons) while still enumerating. Ctrl-D soft-reload
  restarts it. Never probe the REPL while verifying playback.

## Validation

- clap-validator conformance on all 19 — a copy lives at `~/bin/clap-validator`
  on the mini
- validator's denormal test is a TIMING test (denormal input vs normal, warn
  past 2x) and wall-clock-noise-dominated on a loaded build host — same binary
  measures 1.3x-3.2x. Machine-level controlled harness:
  `cargo run --release -p sp1-dsp --example machine_daz_test` — THAT is the
  reliable evidence channel.
- parity goldens (test/parity/) predate VT5/SLAM joining the chain — stem 4
  differs wholesale, intentional machine evolution. Regeneration is an owner
  decision.
