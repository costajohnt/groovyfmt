# CI and pre-commit

Add `--strict` to `--check` or `--lint` to fail the job when a file was skipped (it doesn't parse, isn't UTF-8, nests too deeply or is over 10 MB). It also fails when no Groovy file was found at all, so a job pointed at the wrong directory can't pass. Otherwise such a file passes unchecked.

## GitHub Actions

The action installs the release binary for the runner (Linux or macOS, x64 or arm64, or Windows x64), checks it against its `.sha256`, puts it on `PATH` and runs it with `args`. For a release from v0.14.0 on, which is immutable, it also checks the download against GitHub's release attestation with `gh release verify-asset`, which needs gh 2.81.0 or later on the runner (GitHub's runners have it) and no token permission beyond the default:

```yaml
- uses: actions/checkout@v5
- uses: costajohnt/groovyfmt@v0.32.1
  # with:
  #   args: --check --output-format github   # the default; "" only installs
  #   version: 0.32.1                         # default: the release of the action ref used
  #   token: ${{ github.token }}             # the default
- run: groovyfmt --lint --output-format github
```

`--output-format github` turns findings into annotations on the pull request diff.

Without `version`, the action installs the release named by the `Cargo.toml` at the ref used, so a release tag installs that release. A ref whose version has no release fails with a message naming it. Two such refs are `main` between a version bump and its release, and `v0.9.0`, whose release run failed. For the newest release, set `version: latest`.

On a Windows runner the action's steps run in bash (Git Bash, which GitHub's Windows images have) and unpack the `.zip` with PowerShell's `Expand-Archive`. Later steps find `groovyfmt` on `PATH` in `pwsh`, `cmd` or `bash`. This has not run on a GitHub Windows runner yet.

### Without the action

```yaml
- name: groovyfmt
  env:
    GH_TOKEN: ${{ github.token }}
  run: |
    gh release download --repo costajohnt/groovyfmt --pattern '*x86_64-unknown-linux-musl.tar.gz*'
    shasum -a 256 -c groovyfmt-*.tar.gz.sha256
    tar -xzf groovyfmt-*.tar.gz && mv groovyfmt-*/groovyfmt .
    ./groovyfmt --check --output-format github
    ./groovyfmt --lint --output-format github
```

### Code scanning

`--output-format sarif` uploads lint results to GitHub code scanning ([output formats](output-formats.md#sarif)). `checkstyle` is for Jenkins and other tools that read Checkstyle XML, and `gitlab` for GitLab Code Quality.

## MegaLinter

The [MegaLinter plugin](../mega-linter-plugin-groovyfmt/README.md) runs the lint rules and the formatter inside [MegaLinter](https://megalinter.io).

## pre-commit

```yaml
repos:
  - repo: https://github.com/costajohnt/groovyfmt
    rev: v0.32.1
    hooks:
      - id: groovyfmt        # format in place; or groovyfmt-check to only report
      - id: groovyfmt-lint
```

These hooks run the `groovyfmt` on `PATH`. To have pre-commit build it from source instead (Rust 1.90+ and a C compiler, compiled once per `rev`), use `groovyfmt-source`, `groovyfmt-check-source` and `groovyfmt-lint-source`.

Or point a local hook at the binary on `PATH`:

```yaml
repos:
  - repo: local
    hooks:
      - id: groovyfmt
        name: groovyfmt
        entry: groovyfmt
        language: system
        files: (\.(groovy|gradle|gvy|gy|gsh)|(^|/)Jenkinsfile([_-][^/.~]+)?|[_-]Jenkinsfile|\.(?i:jenkins(file)?))$
```

The hooks take `Jenkinsfile`, `*.jenkinsfile` and `*.jenkins` (any case), `*-Jenkinsfile` and `*_Jenkinsfile`, `Jenkinsfile.groovy`, and `Jenkinsfile_*` or `Jenkinsfile-*` with no dot or `~` in the rest of the name (`Jenkinsfile_k8s`, `Jenkinsfile-release`; a template so named is formatted too, so list it in `exclude`), but not other `Jenkinsfile.*` names: a directory walk reads those first and skips any that is not Groovy (a template, a patch), and pre-commit names files explicitly, which groovyfmt always takes. Add the ones that are pipelines to the hook's `files` yourself.

The hooks match by name, so an extensionless script found only by its `#!groovy` line (which a directory walk takes) isn't matched. List those in `files` too. `types: [groovy]` doesn't help: pre-commit's file identification ([identify](https://github.com/pre-commit/identify)) reads shebangs only of executable files and has no mapping for a `groovy` interpreter, so such a script gets no `groovy` tag.

pre-commit passes the staged files by name, and `exclude` in `.groovyfmt.toml` still applies to them. So generated code stays untouched without repeating the patterns in the hook.

## Gradle

The Gradle plugin (`gradle-plugin/`) adds three tasks:

| Task | Runs | Part of `check` |
|---|---|---|
| `groovyfmtCheck` | `groovyfmt --check` | yes |
| `groovyfmtLint` | `groovyfmt --lint` | yes |
| `groovyfmtFormat` | `groovyfmt` (formats in place) | no |

It downloads the release binary for the machine (Linux or macOS, x86_64 or arm64, or Windows x86_64) into `~/.gradle/groovyfmt/<version>/<target>/`, checks its SHA-256 before unpacking it, and reuses it after that. For the plugin's own version, the default, the plugin carries the checksum (since 0.33.0); for another version it reads the release's `.sha256`. It needs Gradle 7.6 or later on Java 11 or later, and works with the configuration cache.

### Applying it

```groovy
// build.gradle
plugins {
    id 'base'  // or any plugin that adds check, such as java
    id 'io.github.costajohnt.groovyfmt' version '0.32.1'
}

groovyfmt {
    // version = '0.32.1'                          // default: the plugin's own version
    // binary = file('/usr/local/bin/groovyfmt')  // run this binary and download nothing
    // args = ['--strict']                        // added to every run
    // paths = ['src', 'build.gradle']            // default: the project directory
}
```

Then `./gradlew check` checks formatting and runs lint, and `./gradlew groovyfmtFormat` formats in place.

To use an unreleased plugin, build it from a checkout of this repository with `includeBuild` and drop `version` from the `plugins` line:

```groovy
// settings.gradle
pluginManagement {
    includeBuild '../groovyfmt/gradle-plugin'  // path to the checkout
}
```

### Behavior

- A task fails with groovyfmt's own output when files need formatting or lint finds something. It fails with a separate message when groovyfmt itself fails (exit code 2: bad arguments, a bad config, an unreadable file).
- The tasks are never up to date. groovyfmt finds its own files and configs, so Gradle can't tell when they changed.
- Apply the plugin to the root project only. groovyfmt searches the whole directory tree, subprojects included (it skips `build` directories), so one run covers a multi-project build. Applying it to subprojects too would check their files twice.

### Download and tokens

The download needs no token. To avoid GitHub's rate limit for anonymous downloads on shared CI machines, set one of these:

- the environment variable `GROOVYFMT_GITHUB_TOKEN` or `GITHUB_TOKEN`
- the Gradle property `groovyfmt.githubToken` in a `gradle.properties` file

The token is sent only to `api.github.com`, in a header. Don't pass it as `-P` on the command line, because Gradle 7.6 keeps every command-line `-P` value, in plain text, in its configuration cache.

With `--offline` the plugin uses the cached binary and fails if there is none. On Windows on ARM, which has no release binary, set `binary`.

### Without the plugin

With `groovyfmt` on `PATH`:

```groovy
tasks.register('groovyfmtCheck', Exec) {
    group = 'verification'
    commandLine 'groovyfmt', '--check'
}
tasks.register('groovyfmtLint', Exec) {
    group = 'verification'
    commandLine 'groovyfmt', '--lint'
}
check.dependsOn 'groovyfmtCheck', 'groovyfmtLint'
```
