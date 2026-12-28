# Output formats

`--output-format` takes `text` (the default), `github`, `json`, `sarif`, `checkstyle`, `gitlab` or `html`. All but the first two print one document on stdout and no summary line on stderr.

| Format | Works with | Output |
|---|---|---|
| `text` | every mode | file names or `path:line:col: message` lines, then a summary |
| `github` | every mode | GitHub Actions annotations on the pull request diff |
| `json` | `--check`, `--lint`, `--syntax`, formatting in place | one JSON document on stdout ([below](#json)) |
| `sarif` | `--lint`, `--syntax` | a SARIF 2.1.0 log for GitHub code scanning ([below](#sarif)) |
| `checkstyle` | `--lint`, `--syntax` | Checkstyle XML, which Jenkins and many CI tools read ([below](#checkstyle)) |
| `gitlab` | `--lint`, `--syntax` | a GitLab Code Quality report ([below](#gitlab)) |
| `html` | `--lint`, `--syntax` | a page to read or keep as a build artifact ([below](#html)) |

## github

`--output-format github` turns findings into annotations on the pull request diff, and turns each place a file could not be parsed into an annotation too. A lint violation is an `error`, `warning` or `notice` annotation by its [severity](lint.md#severity-and-the-exit-status). [CI](ci.md) shows it in a workflow.

## JSON

With `--output-format json`, stdout holds one JSON document and nothing else, one line per file.

- The summary line is left out, and so are the `-v` / `--strict` lists of skipped files, which the document already has.
- stderr still gets errors and `-v`'s `config:` lines.
- Exit statuses are unchanged. Exit 2 with an empty stdout is a usage or config error.

```console
$ groovyfmt --lint --output-format json
{"version":1,"files":[
{"path":"A.groovy","status":"unchanged","skip_reason":null,"diagnostics":[{"rule":"UnusedImport","severity":"warning","message":"The [a.b.Unused] import is never referenced","line":1,"column":1,"end_line":1,"end_column":18,"fixable":true}]},
{"path":"Broken.groovy","status":"skipped","skip_reason":"parse error","diagnostics":[{"rule":"ParseError","severity":"warning","message":"expected `}` to close the `{` on line 1","line":1,"column":10,"end_line":1,"end_column":10,"fixable":false}]}
],"summary":{"files":2,"unchanged":1,"would_reformat":0,"reformatted":0,"fixed":0,"skipped":1,"errors":0,"diagnostics":2}}
```

The schema is versioned. `version` changes whenever a field is removed or changes meaning. New fields may be added within a version.

| Field | Meaning |
|---|---|
| `version` | `1` |
| `files[].path` | the file as the text output names it, relative to where groovyfmt runs when it was found by a walk from there (a name that isn't UTF-8 is shown with replacement characters) |
| `files[].status` | `unchanged`, `would_reformat` (`--check`), `reformatted` (in place), `fixed` (`--lint --fix`), `skipped` (not parsed, not UTF-8, over 10 MB, nested too deeply, or not formattable) or `error` (unreadable, or the write failed). `--lint` without `--fix` and `--syntax` never change files, so a file they read is `unchanged` |
| `files[].skip_reason` | for `skipped` and `error`, why (`parse error`, `not valid UTF-8`, an I/O error); with `--fix`, `not fixed: <why>` for a file whose fix failed a check; else `null` |
| `files[].diagnostics[]` | lint violations (`--lint`, enabled rules only) and, for a file that doesn't parse, the places groovyfmt could not parse (rule `ParseError`, in every mode, at most 10 per file) |
| `rule`, `severity`, `message` | the rule name, its [severity](lint.md#severity-and-the-exit-status) in the config (`warning` unless set; `error` or `info`), and the message text (the same as the text output, unescaped) |
| `line`, `column`, `end_line`, `end_column` | 1-based; columns count characters; the end is just past the flagged code |
| `fixable` | whether `--lint --fix` would fix it |
| `summary` | counts of files by status (`errors` counts `error`) and of diagnostics; with a baseline in use, also `baselined` (violations it held back) and `stale_baseline_entries`; with `--fail-on` or a config's `fail_on`, also `below_fail_level` (violations not severe enough to fail the run) |

Strings are standard JSON. Every control character and bidirectional text control is escaped, and so is a `[` after `##` (as `\u005b`). So file names and quoted source can't act as terminal escapes or GitHub Actions workflow commands when the document is printed in a log. A JSON parser reads back the original text.

Suppressed and baselined violations are left out ([lint](lint.md#suppressing-reports)).

## SARIF

`--output-format sarif`, with `--lint` or `--syntax`, prints a SARIF 2.1.0 log of the same diagnostics. A `](` in a message becomes `] (`, since SARIF reads `[text](url)` as a link. Every rule (and `ParseError`) is described from the rule table. A result's `level` is its [severity](lint.md#severity-and-the-exit-status), `note` for info. A rule's `helpUri` is its section of [lint](lint.md#rules). Upload it to GitHub code scanning:

```yaml
- run: groovyfmt --lint --output-format sarif > groovyfmt.sarif || true
- uses: github/codeql-action/upload-sarif@v4
  with:
    sarif_file: groovyfmt.sarif
```

Suppressed and baselined violations are left out. SARIF doesn't list baselined ones as suppressed results.

A lint result has the partial fingerprint `groovyfmtLine/v1`: the hash of its line that a [baseline](lint.md#baseline) stores, then `:` and its index among the violations of that rule on lines with that hash. It stays the same when the line moves. GitHub matches alerts by its own fingerprint, `primaryLocationLineHash`, which the upload action works out, so groovyfmt doesn't write that one.

## Checkstyle

`--output-format checkstyle` prints the XML of Checkstyle's own report: a `<file>` for each file with diagnostics, and in it an `<error>` for each, with `line`, `column`, `severity` (`error`, `warning` or `info`), `message` and `source` (`groovyfmt.UnusedImport`). With the Jenkins Warnings plugin:

```groovy
sh 'groovyfmt --lint --output-format checkstyle > groovyfmt.xml || true'
recordIssues tools: [checkStyle(pattern: 'groovyfmt.xml', id: 'groovyfmt', name: 'groovyfmt')]
```

A control character or bidirectional text control in a file name or message is shown as the text output shows it (`\u{1b}`), since XML can't hold most of them.

## GitLab

`--output-format gitlab` prints GitLab's Code Quality JSON. Run it from the root of the repository with relative paths, since GitLab reads paths from there.

```yaml
groovyfmt:
  script:
    - groovyfmt --lint --output-format gitlab > gl-code-quality-report.json
  artifacts:
    when: always
    reports:
      codequality: gl-code-quality-report.json
```

An error is `major`, a warning `minor` and info `info`. A `fingerprint` is made of the path, the rule and the line's hash and index, as in SARIF, so a violation that only moved isn't new in a merge request.

## HTML

`--output-format html` prints one page: the summary line, then each file that has diagnostics or was skipped. It has no script and loads nothing, and its `Content-Security-Policy` forbids both. Everything from your files is escaped.
