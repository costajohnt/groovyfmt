#!/usr/bin/env bash
# Runs an installed groovyfmt on an unformatted file in ./try: --version, a check that fails,
# formatting, a check that passes.   try-groovyfmt.sh <version> <command>...
set -euo pipefail
version=${1:?usage: try-groovyfmt.sh <version> <command>...}
shift

rm -rf try
mkdir try
printf 'class A {\ndef f() {\nprintln 1\n}\n}\n' > try/A.groovy
test "$("$@" --version)" = "groovyfmt $version"
status=0
# in the container the directory is the working one, so no path is named
if [ "$1" = docker ]; then files=(); else files=(try); fi
"$@" --check ${files[@]+"${files[@]}"} || status=$?
test "$status" -eq 1
"$@" ${files[@]+"${files[@]}"}
"$@" --check ${files[@]+"${files[@]}"}
