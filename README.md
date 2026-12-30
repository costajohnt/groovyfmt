<img src="https://raw.githubusercontent.com/costajohnt/groovyfmt/main/docs/banner.png" width="100%" alt="groovyfmt: fast formatter and linter for Groovy, Gradle and Jenkinsfiles">

A fast formatter and linter for Groovy, Gradle build scripts and Jenkinsfiles. One static binary, no JVM. Written in Rust on a [tree-sitter](https://tree-sitter.github.io/) grammar.

It has all of npm-groovy-lint's rules and reads its `.groovylintrc.json`, so you can [switch](#switching-from-npm-groovy-lint) without a new configuration.

By default the formatter re-indents every line from the parse tree, trims trailing whitespace and collapses runs of blank lines; spacing within lines and line wrapping are opt-in ([formatting](https://github.com/costajohnt/groovyfmt/blob/main/docs/formatting.md)).

```console
$ groovyfmt --check --diff build.gradle
--- a/build.gradle
+++ b/build.gradle
@@ -1,8 +1,8 @@
 dependencies {
-        implementation 'org.slf4j:slf4j-api:2.0.9'
+    implementation 'org.slf4j:slf4j-api:2.0.9'
 }
 tasks.register('hello') {
-  doLast {
-println 'hello'
-      }
+    doLast {
+        println 'hello'
+    }
 }
would reformat 1 of 1 files
```

```console
$ groovyfmt --check
Jenkinsfile
test/groovy/BaseTest.groovy
...
would reformat 27 of 27 files
$ groovyfmt
reformatted 27 of 27 files
$ groovyfmt --lint
test/groovy/BaseTest.groovy:2:1: UnusedImport: The [mock.CurrentBuild] import is never referenced (fixable)
...
10 violations in 27 files (UnnecessaryGroovyImport 1, UnusedImport 9)
```

<sub>Run on [jenkins-infra/pipeline-library](https://github.com/jenkins-infra/pipeline-library).</sub>

- **Safe.** Formatting changes whitespace only by default. Output is re-parsed and token-compared with the input, and a file is left untouched if anything else would change. Files that don't parse are never touched.
- **Fast.** Linting 27 projects, 4,571 files in all, takes 0.82 s. npm-groovy-lint takes 142 s with its server already running ([comparison](https://github.com/costajohnt/groovyfmt/blob/main/docs/comparison.md#time-and-memory)).
- **No JVM, no build.** [Spotless](https://github.com/diffplug/spotless) formats Groovy with the Eclipse formatter on a JVM, inside a Gradle or Maven build. groovyfmt is one binary that runs anywhere.
- **Broad.** 99.6% of a 24,019-file corpus (grails-core, groovy, gradle, spock, nextflow and more) parses ([coverage](https://github.com/costajohnt/groovyfmt/blob/main/docs/coverage.md)).
- **Tested on real code.** Run against more than 6,000 open source repositories without changing what any file means. Bugs it found have been fixed upstream in Apache Solr, Apache Beam, Spinnaker, GoCD, graphql-java, Nextflow and others: 22 merged so far.

## Install

```sh
brew trust costajohnt/tap                   # Homebrew 7+ (macOS, Linux)
brew install costajohnt/tap/groovyfmt
npm install --save-dev groovyfmt            # or: npx groovyfmt --check
cargo install --locked groovyfmt            # Rust 1.90+ and a C compiler
docker run --rm -v "$PWD:/src" -w /src ghcr.io/costajohnt/groovyfmt --check
```

Homebrew 7 loads formulae from third-party taps only once they are trusted; without `brew trust` the install fails with `Refusing to load formula costajohnt/tap/groovyfmt from untrusted tap costajohnt/tap`. On an older Homebrew with no `brew trust` command, run only the install line.

Prebuilt binaries for Linux (static musl), macOS and Windows, each with a `.sha256`, are on every [release](https://github.com/costajohnt/groovyfmt/releases). See also [Windows](https://github.com/costajohnt/groovyfmt/blob/main/docs/windows.md).

In a Gradle build, the [Gradle plugin](https://github.com/costajohnt/groovyfmt/tree/main/gradle-plugin) adds `groovyfmtCheck` and `groovyfmtLint` to `check`: `id 'io.github.costajohnt.groovyfmt' version '0.35.1'`.

## Switching from npm-groovy-lint

Run it next to your current linter. It uses the project's `.groovylintrc.json`, and `groovylint-disable` comments keep working:

```sh
npx groovyfmt --lint       # the lint rules
npx groovyfmt --check      # the layout rules, such as Indentation
```

We ran both on 27 public projects that use npm-groovy-lint, each with its own configuration:

| | npm-groovy-lint 19.0.3 | groovyfmt 0.35.0 |
|---|---:|---:|
| Lint all projects | 142 s, 285 s without its server | 0.82 s |
| Most memory | 2.4 GB | 114 MB |
| Files that no longer parse after fixes | 11 | 0 |
| Reports left after fixes, of 12,704 | 6,168 | 6,405 |
| The same without those 11 files, of 12,252 | 6,152 | 6,017 |

All of its 390 rules are covered, 368 by a rule of the same name and 22 by the formatter. 90% of its reports stay. Most of the others are false alarms, or left out on purpose.

groovyfmt doesn't compile your code, and doesn't run rules written in Groovy or read a `.groovylintrc.js`. The [comparison](https://github.com/costajohnt/groovyfmt/blob/main/docs/comparison.md) lists every difference, also where npm-groovy-lint is better.

## Usage

| Command | Does |
|---|---|
| `groovyfmt` | format files under the current directory in place |
| `groovyfmt --check` | list files that would change, exit 1 if any (`--diff` to show them) |
| `groovyfmt --lint` | report lint violations, exit 1 if any |
| `groovyfmt --lint --fix` | fix what the rules mark [fixable](https://github.com/costajohnt/groovyfmt/blob/main/docs/lint.md#fixing) (imports, semicolons, removed Gradle syntax and more), report the rest |
| `groovyfmt --syntax` | report parse errors |
| `groovyfmt --explain <Rule>` | explain a lint rule |
| `groovyfmt --suggest-style` | suggest indent settings that fit existing code |

Exit status: 0 clean, 1 something to fix, 2 error. Picks up `*.groovy`, `*.gradle`, `*.gvy`, `*.gy`, `*.gsh`, Jenkinsfiles and groovy `#!` scripts. Kotlin DSL scripts (`build.gradle.kts`) are not handled. [Command line](https://github.com/costajohnt/groovyfmt/blob/main/docs/usage.md) has every option.

## Configuration

`.groovyfmt.toml`, found by walking up from each file:

```toml
indent = 4
continuation_indent = 8     # default: same as indent
use_tabs = false
normalize_spacing = false   # also fix spaces between tokens
max_line_length = 120       # wrap long lines where safe (default: off)
exclude = ["generated/**"]

[lint]                      # turn rules on or off
UnnecessaryGString = true
```

Without one, a project's `.groovylintrc.json` or `.groovylintrc.yml` (npm-groovy-lint's configuration) [is used](https://github.com/costajohnt/groovyfmt/blob/main/docs/configuration.md#npm-groovy-lints-configuration).

`// groovyfmt: off` / `// groovyfmt: on` protect a region. More in [Formatting](https://github.com/costajohnt/groovyfmt/blob/main/docs/formatting.md) and [Configuration](https://github.com/costajohnt/groovyfmt/blob/main/docs/configuration.md).

## Linting

417 rules, 87 on by default (`groovyfmt --rules`).
- General rules follow [CodeNarc](https://codenarc.org/) names. `groovyfmt --import-codenarc <config>` converts a CodeNarc or npm-groovy-lint config.
- Jenkinsfile, Gradle and Spock rules catch mistakes that otherwise surface only when a build runs, such as Gradle 9 and Groovy 4 removals.
- `// groovyfmt-ignore` or `@SuppressWarnings` suppress a report; `--write-baseline` lets you adopt lint gradually.

```console
$ groovyfmt --lint
build.gradle:3:1: GradleRemovedApi: The project property `sourceCompatibility` was removed in Gradle 9.0 with the plugin conventions; use java { sourceCompatibility = ... }
```

[Lint](https://github.com/costajohnt/groovyfmt/blob/main/docs/lint.md) has every rule. [Output formats](https://github.com/costajohnt/groovyfmt/blob/main/docs/output-formats.md) covers JSON, SARIF and GitHub annotations.

## CI

```yaml
- uses: actions/checkout@v5
- uses: costajohnt/groovyfmt@v0.35.1      # runs groovyfmt --check --output-format github
- run: groovyfmt --lint --output-format github
```

pre-commit:

```yaml
repos:
  - repo: https://github.com/costajohnt/groovyfmt
    rev: v0.35.1
    hooks:
      - id: groovyfmt        # or groovyfmt-check
      - id: groovyfmt-lint
```

[CI](https://github.com/costajohnt/groovyfmt/blob/main/docs/ci.md) covers action inputs, SARIF upload, `--strict` and the Gradle plugin.

## Editors and agents

`groovyfmt --lsp` is a language server: formatting, parse errors and lint as you type, fixes as code actions. Extensions for [VS Code](https://github.com/costajohnt/groovyfmt/tree/main/editors/vscode) and [JetBrains IDEs](https://github.com/costajohnt/groovyfmt/tree/main/editors/jetbrains); setup for Neovim, Helix and Zed in [Editors](https://github.com/costajohnt/groovyfmt/blob/main/docs/editors.md).

Coding agents editing a Jenkinsfile have no compiler to catch a broken file. `groovyfmt --syntax <file>` answers in milliseconds. [Coding agents](https://github.com/costajohnt/groovyfmt/blob/main/docs/agents.md) has an `AGENTS.md` snippet and a Claude Code hook.

## Contributing

[CONTRIBUTING.md](https://github.com/costajohnt/groovyfmt/blob/main/CONTRIBUTING.md) has the setup and how to pick something to work on. Issues labelled [good first issue](https://github.com/costajohnt/groovyfmt/labels/good%20first%20issue) are a good start. [Development](https://github.com/costajohnt/groovyfmt/blob/main/docs/development.md) covers the corpus workflow, grammar changes and releases.

## License

MIT
