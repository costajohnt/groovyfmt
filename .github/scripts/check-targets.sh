#!/usr/bin/env bash
# Fails unless every client that downloads or packages a release names exactly the targets
# ci.yml builds (Homebrew: all but Windows; Docker: Linux). The Gradle plugin puts its target
# together from the OS and architecture, which its own tests cover. Run from the repository root.
set -euo pipefail

names() { grep -oE '(x86_64|aarch64)-(unknown-linux-musl|apple-darwin|pc-windows-gnu)' | sort -u; }
built=$(sed -n '/^        target:$/,/^        # /p' .github/workflows/ci.yml | names)
test "$(wc -l <<< "$built")" -ge 5

status=0
check() {
  local file=$1 want=$2
  if ! diff <(echo "$want") <(names < "$file"); then
    echo "::error file=$file::the targets differ from the ones ci.yml builds (< built, > named here)"
    status=1
  fi
}
jetbrains=editors/jetbrains/src/main/kotlin/io/github/costajohnt/groovyfmt/intellij/Binary.kt
for file in action.yml npm/build.mjs editors/vscode/src/binary.ts "$jetbrains"; do check "$file" "$built"; done
check packaging/homebrew/render.sh "$(grep -v windows <<< "$built")"
check packaging/docker/context.sh "$(grep linux <<< "$built")"
exit $status
