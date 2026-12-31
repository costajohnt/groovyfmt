# Command line

```text
groovyfmt [OPTIONS] [PATH]...
```

`groovyfmt --help` prints the same reference in short form.

## Modes

| Command | Does |
|---|---|
| `groovyfmt` | format files in place |
| `groovyfmt --check` | list files that would be reformatted, exit 1 if any |
| `groovyfmt --check --diff` | print a unified diff of what formatting would change, exit 1 if any |
| `groovyfmt --lint` | report lint violations, exit 1 if any (or by [severity](lint.md#severity-and-the-exit-status)) |
| `groovyfmt --lint --fix` | fix what the [lint rules](lint.md#fixing) mark fixable (imports, semicolons, removed Gradle syntax and more), then report the rest; `--fix=A,B` fixes only those rules, `--fix=-A,-B` all but those ([lint](lint.md#choosing-what-to-fix)) |
| `groovyfmt --syntax` | only parse, and report each place groovyfmt could not parse, exit 1 if any |
| `groovyfmt --stdin` | format stdin to stdout, for editors |
| `groovyfmt --lint --stdin` | report the lint violations in stdin, in any output format ([editors](editors.md#linting-through-stdin)) |
| `groovyfmt --lsp` | serve the Language Server Protocol on stdin and stdout ([editors](editors.md)) |
| `groovyfmt --rules` | list lint rules, whether each is on, and what in the config decides it ([lint](lint.md#presets)) |
| `groovyfmt --explain <Rule>` | explain a lint rule: why it matters, an example, whether `--fix` fixes it, how to turn it off |
| `groovyfmt --suggest-style` | suggest the indent settings that fit the code, writing nothing ([configuration](configuration.md#finding-the-settings-that-fit)) |
| `groovyfmt --import-codenarc <file>...` | print the `[lint]` table that carries over a CodeNarc configuration, and what it can't carry over, writing nothing ([lint](lint.md#migrating-from-codenarc)) |

## Options

| Option | Effect |
|---|---|
| `--config <file>` | use this config for every file ([configuration](configuration.md)) |
| `--indent <n>` | override the indent of whichever config applies |
| `--stdin-filepath <path>` | with `--stdin`, find the config as if formatting this path ([editors](editors.md#formatting-through-stdin)) |
| `--output-format text\|github\|json\|sarif\|checkstyle\|gitlab\|html` | see [output formats](output-formats.md) |
| `--strict` | list skipped files and exit 1 if there are any or no Groovy file was found, with `--check`, `--lint` or in place |
| `--force` | read every file named on the command line as Groovy, whatever its name |
| `--diff` | with `--check` or `--lint --fix`, print a diff and write nothing ([below](#diffs)) |
| `--lines <start>-<end>` | change only these lines ([below](#formatting-some-lines)) |
| `--changed-since <rev>` | only files that differ from a git revision ([below](#only-changed-files)) |
| `--fail-on <level>` | with `--lint`, exit 1 only for violations of this severity or above: `error`, `warning`, `info` (the default) or `none` ([lint](lint.md#severity-and-the-exit-status)) |
| `--baseline <file>`, `--write-baseline[=file]` | lint against a baseline ([lint](lint.md#baseline)) |
| `-v`, `--verbose` | also list skipped files, where each failed to parse, and timing |
| `-V`, `--version` | print the version |
| `--` | treat every later argument as a path |

## Exit status

| Status | Meaning |
|---|---|
| 0 | clean |
| 1 | files need formatting, lint found something at or above the fail level, a file doesn't parse (`--syntax`), or, with `--strict`, files were skipped or none were found |
| 2 | an error: bad arguments, a bad config, an unreadable file, or `--stdin` input that can't be formatted |

## Which files

With no paths, groovyfmt works on the current directory.

Directories are searched for `*.groovy`, `*.gradle`, `*.gvy`, `*.gy`, `*.gsh`, and pipelines named `Jenkinsfile`, `Jenkinsfile.*`, `Jenkinsfile_*`, `Jenkinsfile-*` (`Jenkinsfile_k8s`), `*-Jenkinsfile`, `*_Jenkinsfile` (`jenkins/rstan-Jenkinsfile`), `*.jenkinsfile` or `*.jenkins` (those two in any case, so `ci/release.Jenkinsfile` too), the names the [editor plugins](editors.md) treat as Groovy. A `Jenkinsfile.*`, `Jenkinsfile_*`, `Jenkinsfile-*`, `*-Jenkinsfile`, `*_Jenkinsfile` or `*.jenkins` not ending in `.groovy` is read first: one that doesn't parse is still taken, so `--syntax`, `--check` and `--strict` report a broken pipeline as they do a `Jenkinsfile`, unless it reads as something other than Groovy. That is a hidden file (a `.jenkins` marker), a first line that is a `#!` for another program (`#!/bin/bash`), or a syntax error on a line starting with `#` (a shell or YAML comment) or a template tag (`{%`, `{#`, `<%`, `{{#`, `{{/`, `<#`), or a first line past blank lines and `#` comments that starts a Dockerfile (`FROM `, `ARG `, as in a `Dockerfile.jenkins`); such a file is left out without a word. One whose suffix says it is something else (`Jenkinsfile.md`, `Jenkinsfile_k8s.md`, `.txt`, `.bak`, `.yml`, `.json`, `.j2`, `.tpl`, `.ftl`, `.patch`, `.ini` and a few more) or ending in `~` isn't even read. A `.gsh` that starts with a `#version`, `#include`, `#define`, `#ifdef`, `#ifndef` or `#extension` directive, after any blank lines and `//` or `/* */` comments (a license header), is a GLSL shader and is left out. A file with no extension (`bin/release`, but not one ending in `~`) is taken when its first line is a `#!` that runs groovy: `#!groovy`, `#!/usr/bin/groovy` or `#!/usr/bin/env groovy`, with or without arguments. Only its first 256 bytes are read for that; a file with any other extension is never opened. The search skips:

- hidden directories, except the ones projects keep CI pipelines and scripts in: `.ci`, `.jenkins`, `.github`, `.gitlab`, `.circleci`, `.buildkite`, `.pipelines` and `.azure-pipelines` (so `.git`, `.gradle`, `.idea` and the like stay skipped)
- `out`, `target` and `node_modules`
- `build`, Gradle's output directory, when its project has a build file and no `src` directory lies between them. The project is the nearest directory above the `build` directory holding a `build.gradle`, `build.gradle.kts`, `settings.gradle`, `settings.gradle.kts`, `pom.xml` or `.git`, so `sub/build` is skipped even when `sub` has no build file of its own. Under `src` it is a package (`src/main/groovy/org/acme/build`) and is searched; a `src` above the project (a checkout under `~/src`) doesn't count. In a repository with a `.git` but no build file (a Jenkins job repository's `jobs/build/`) it is an ordinary directory and is searched. With none of those above it, a `src` anywhere in its path makes it a package. It is searched too when it holds a Groovy file itself, where Gradle makes only directories, or when the project has a `pom.xml` and no Gradle build file, as Maven's output is in `target`. In both cases the project must be in a git repository that has a `.gitignore`, none of which names a `build`: a pipeline library that keeps its scripts in `pipelines/build`
- anything matching the config's [`exclude`](configuration.md#exclude) patterns

`-v` reports each skipped directory and why (`skipped dir jobs/build: build output`). A file named on the command line is processed even inside a skipped directory, unless it or a directory above it matches `exclude`.

A file named on the command line must still be Groovy by its name. That means one of:

- a name a directory search would find
- any pipeline named `Jenkinsfile.*`, `Jenkinsfile_*`, `Jenkinsfile-*`, `*-Jenkinsfile`, `*_Jenkinsfile`, `*.jenkinsfile` or `*.jenkins`, whatever it holds
- a script whose first line is a `#!` that runs groovy, whatever its name or extension

Any other named file (a Makefile or YAML file passed by `groovyfmt *`) is skipped and listed under `-v` or `--strict` as `not a Groovy file`. `--force` reads every named file as Groovy whatever its name.

These files are skipped and listed under `-v` or `--strict`:

- files that aren't valid UTF-8
- files that aren't regular files
- files larger than 10 MB
- files that would need more than 200 columns of indentation (50 levels at the default indent)
- files that don't parse ([below](#parse-errors))

### Symlinks

- Symlinks inside searched directories are not followed.
- A symlink named on the command line is followed. A linked file is formatted and the link stays a link. A linked directory is searched.
- A named link (to a file or a directory) whose target is outside the working directory is read by `--check` and `--lint`, but nothing is rewritten through it. Formatting it in place is an error.
- This applies only when the argument itself is a link. `../other-project` or an absolute path is formatted as usual.

## Parse errors

A file groovyfmt can't parse is never formatted or linted. `--syntax` lists where parsing failed, one line per place, up to 10 per file and then a count of the rest. It also lists a shebang (`#!`) after the first line, which parses and is still formatted but which Groovy 2.4, 3 and 4 reject. So is a dotted map key or named argument, `[a: 1, b.c: 2]` or `f(b.c: 2)`, which Groovy wants quoted (`'b.c'`) or in parentheses (`(b.c)`). So is a method declared in a closure or block, `{ def f(n) { n } }`; Groovy takes one only at a script's top level or in a class. So is a line ending in type arguments after a dot, `type = LibraryType.<LIBRARY_TYPE>` (as in a template), which the grammar joins to the next line and Groovy rejects (`A.<T>name` on one line is fine); a file with one is not formatted. `-v` and `--strict` show the same lines under each skipped file, and `--stdin` prints them after its error.

```console
$ groovyfmt --syntax
Jenkinsfile:4:14: could not parse: `{` is never closed in a closure
src/Build.groovy:12:21: could not parse: expected `)` to close the `(` on line 12
could not parse 2 of 31 files
```

Columns count characters. The message names the bracket left open when there is one. Otherwise it quotes the text the grammar stopped at and says where it was (in an argument list, at the top level).

The message only means groovyfmt could not parse the code. The grammar is not the Groovy compiler, and about 0.5% of valid files don't parse ([coverage](coverage.md)).

Exit status is 0 when every file parses, 1 when one doesn't, and 2 on errors. `--output-format github` turns each place into an annotation.

### Nextflow

`*.nf` files are searched for only where a configuration of npm-groovy-lint is in use ([configuration](configuration.md#npm-groovy-lints-configuration)), since that tool lints and formats them. `groovyfmt main.nf` and `groovyfmt --check main.nf` format a file you name under any configuration.

Formatting a `.nf` file leaves more as it is than elsewhere:

- The sections `script:`, `shell:` and `stub:` of a process don't change, spaces and blank lines included. Only the line of the label is indented.
- What is indented deeper than a label above it stays one level deeper: below `exec:` or `main:`, or in a `branch { }`. The first statement below the label decides.
- No line is wrapped, whatever `max_line_length` says.
- In a file with types that aren't Groovy (below), only the indentation, spaces at the end of a line and blank lines change, also with `normalize_spacing`.

Nextflow's types aren't Groovy, and are read in `.nf` files only, also by the language server and by `--syntax --force`:

```text
names: List<String> = ['a', 'b']
file2: Path?
samples: Channel<Sample> { path 'fastq' }
def isEven(n: Integer) -> Boolean { n % 2 == 0 }
```

The rules take such a name as declared with a type, and a class named in one as used. A fix never changes a type. `?` after a type written before the name (`Path? index`) or after `as` isn't read. A file with that is skipped with a `ParseError`.

There is no setting that leaves out single files next to a `.groovylintrc.json`. To take no `.nf` file, name the directories to lint or format instead of the whole project:

```console
$ groovyfmt --lint lib/ src/main/groovy/
```

You can also convert the configuration to a `.groovyfmt.toml` with `--import-codenarc`: no `.nf` file is searched for then, and the result says so when there are any.

## Changing less

### Diffs

`--check --diff` prints a unified diff of what formatting would change instead of the file names, and writes nothing. `--lint --fix --diff` does the same for the fixes. Exit statuses don't change.

The diff names files `a/<path>` and `b/<path>` as the text output names them, so from the same directory `git apply` or `patch -p1` applies it.

A diff has to print file content as it is. So a `# groovyfmt: <path>: diff not shown` line takes the place of the diff (both tools skip it) for a file when:

- its name holds a control character, a bidirectional text control, `"` or `\`
- its diff would print a control character other than a tab, a bidirectional embedding, override or isolate (U+202A to U+202E, U+2066 to U+2069), `##[`, or a line starting with `::`

That keeps a file name or content from forging a patch header or acting on a terminal or a CI log. The name is checked before it goes into the `---` and `+++` lines, and the patch is checked as a whole. Files with CR LF line endings diff as they are, since that CR only ends a line. A CR anywhere else withholds the diff.

### Formatting some lines

`--lines <start>-<end>` changes only those lines, for one file or `--stdin`, as editors do for a selection. Ranges are 1-based and inclusive, and the option can be repeated. Every other line comes out byte for byte as it was.

Indentation comes from the whole parse tree, so the whole file is formatted and the original text put back outside the ranges. The result goes through the same token check as formatting.

No line is added or removed. A blank line formatting would drop is emptied instead, so the lines after a range keep their numbers, and running it again with the same ranges changes nothing. The exception is [line wrapping](formatting.md#line-wrapping), whose pieces replace a wrapped line inside a range.

### Only changed files

`--changed-since <rev>` limits a run (formatting, `--check`, `--lint`, `--syntax`) to files under the working directory that differ from git revision `rev` in the working tree or index, plus untracked files git doesn't ignore. Those files are formatted whole.

It runs `git diff --name-only -z --relative <rev> --` and `git ls-files -z --others --exclude-standard`, with the repository's own `core.fsmonitor` and hooks off. `rev` can't start with `-`. A missing git, or a directory outside a repository, is an error (exit 2).
