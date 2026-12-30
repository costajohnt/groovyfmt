# Contributing to groovyfmt

Bug reports, fixes and documentation are all welcome. A file that groovyfmt gets wrong is the most useful
thing you can send.

## Finding something to work on

- [`good first issue`](https://github.com/costajohnt/groovyfmt/labels/good%20first%20issue): small, with the
  file, the cause and the expected result written down.
- [`help wanted`](https://github.com/costajohnt/groovyfmt/labels/help%20wanted): larger, or needs some digging.

Comment on the issue before you start, so two people don't do the same work. If part of it is unclear, ask
there. For something larger that has no issue yet, open one first.

## What to expect

- I aim to reply to every issue and pull request within two days. If you've waited a week, comment on it. A
  reminder is welcome.
- A review says what has to change before merging. I may fix small leftovers myself afterwards.
- If I can't take a change, I'll tell you why.
- AI tools are fine, and I use them too. Read and run the change yourself first, and say what you tested.
- Release notes credit the people whose changes are in them.

## Reporting a bug

Open an [issue](https://github.com/costajohnt/groovyfmt/issues/new/choose) with the smallest Groovy source
that shows it, the command, what groovyfmt did and what you expected. Add `groovyfmt --version` and your
`.groovyfmt.toml` or `.groovylintrc.json` if you have one.

These are always bugs:

- Formatting changed something other than whitespace, in the default configuration.
- `--lint --fix` changed what the code does.
- `--syntax` reports an error in code that Groovy compiles, or a valid file is skipped.

## Setup

You need Rust (1.90 or newer, with `rustfmt` and `clippy`) and a C compiler for the grammar. No JVM and no
Groovy.

Fork the repository, then:

```sh
git clone https://github.com/YOUR_USERNAME/groovyfmt.git
cd groovyfmt
cargo test
cargo run -- --lint path/to/File.groovy
```

`cargo run -- --tree <file>` prints the parse tree, which helps with most changes.

## Where things are

| Path | What it is |
|---|---|
| `src/format.rs`, `src/format/` | the formatter |
| `src/lint.rs`, `src/lint/` | the lint rules, grouped by topic |
| `src/fix.rs` | applies the fixes of `--lint --fix` and checks the result |
| `src/main.rs` | the command line |
| `src/lsp.rs` | the language server |
| `tests/cli.rs` | tests that run the binary |
| `tests/fixtures/` | sources the formatter must handle without changing the code |
| `grammar/` | a copy of the grammar; don't edit it here ([how to change it](docs/development.md#changing-the-grammar)) |
| `editors/`, `gradle-plugin/` | the VS Code, JetBrains and Gradle plugins |

## Making a change

- Add a test that fails without your change. For the formatter, a file in `tests/fixtures/` is checked by
  itself: the code stays the same, and formatting it twice changes nothing more.
- A lint rule's `description`, `why`, `bad` and `good` texts are what `--explain` prints. A test checks that
  the rule reports `bad`, not `good`. If you change what a rule reports, update [docs/lint.md](docs/lint.md).
- When a rule can't be sure, it says nothing. A missed report is better than a false one.
- Add a line under "Unreleased" in `CHANGELOG.md` if users will notice the change.

## Before you push

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

CI runs these on Linux and macOS, runs the tests on Rust 1.90, and builds the Linux and Windows binaries. On
your first pull request it waits until a maintainer approves the run. `scripts/ci-local.sh` runs the Linux part
in one go. [Development](docs/development.md) covers corpus runs, the grammar and releases.

Keep a pull request to one topic, and say what you ran to check it.
