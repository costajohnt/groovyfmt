# groovyfmt in MegaLinter

A [MegaLinter](https://megalinter.io/latest/plugins/) plugin that runs groovyfmt on Groovy code, Gradle build scripts and Jenkinsfiles. In `.mega-linter.yml`:

```yaml
PLUGINS:
  - https://raw.githubusercontent.com/costajohnt/groovyfmt/main/mega-linter-plugin-groovyfmt/groovyfmt.megalinter-descriptor.yml
```

MegaLinter recommends replacing `main` in that URL with a commit, so the plugin can't change under you.

It adds two linters:

| Key | Runs | With `APPLY_FIXES` |
|---|---|---|
| `GROOVY_GROOVYFMT` | `groovyfmt --lint` | `groovyfmt --lint --fix` |
| `GROOVY_GROOVYFMT_FORMAT` | `groovyfmt --check --diff` | formats the files in place |

Lint findings fail the run. Formatting differences are a warning, MegaLinter's default for formatters. If you use `ENABLE_LINTERS`, add the keys you want to it. MegaLinter's own `GROOVY_NPM_GROOVY_LINT` keeps running beside them unless you disable it.

- **Configuration:** groovyfmt finds the nearest `.groovyfmt.toml` for each file, as on the [command line](../docs/configuration.md).
- **Files that don't parse** are skipped and don't fail the run. To make them fail, set `GROOVY_GROOVYFMT_ARGUMENTS: "--strict"`.
- **Nextflow** files (`.nf`) are not supported.
- **Install:** the plugin downloads the release binary for x64 or arm64 Linux and checks it against a SHA-256 written in the descriptor. MegaLinter's native mode installs nothing for plugins, so install groovyfmt yourself there.
- **SARIF:** with `SARIF_REPORTER: true`, MegaLinter 10.2.0 shows one false warning for `GROOVY_GROOVYFMT_FORMAT` when it formats files.
