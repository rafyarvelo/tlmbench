# The app and the page give the same verdicts

Three small generated files and a `.tlmbench/` of check sets and recipes, with what the app finds in them (`expected.json`).
Three tests hold everything that runs checks to that one file:

- `crates/store/tests/checks_agree.rs`: the app's calls (`Store::open`, `Store::run_checks`), which also writes it;
- `crates/web/src/checks.rs`: the page's core, run natively, as one core and as the page hands a file to its checks Worker;
- `app/ui/tests/t_browserchecks.js`: the built page in Chromium, opening this folder.

`cases.json` lists the files, the adjustments a case has, and the value labels and limits of `.tlmbench/channels.toml` as
the page is told them. `later.toml` and `broken.toml` don't read on purpose. After a change meant to alter results,
`TLMBENCH_BLESS=1 cargo test -p tlmbench-store --test checks_agree` writes `expected.json` again; read the diff first.
