#!/usr/bin/env bash
# Fails unless each release archive in <dir> has the SHA-256 that the job that built it gave
# as an output (DIGESTS, a JSON object by target). Artifacts are shared by every job of a run;
# outputs are not, so this shows an archive replaced on the way.
#   DIGESTS='{"x86_64-unknown-linux-musl": "..."}' verify-archives.sh <dir> [how many are wanted]
set -euo pipefail
dir=${1:?usage: verify-archives.sh <dir> [count]}
want=${2:-1}

n=0
for file in "$dir"/groovyfmt-v*.tar.gz "$dir"/groovyfmt-v*.zip; do
  [ -f "$file" ] || continue
  name=$(basename "$file")
  target=$(sed -E 's/^groovyfmt-v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?-((x86_64|aarch64)-[a-z0-9-]+)\.(tar\.gz|zip)$/\2/' <<< "$name")
  built=$(jq -r --arg target "$target" '.[$target] // ""' <<< "$DIGESTS")
  actual=$(shasum -a 256 "$file" | cut -d ' ' -f 1)
  if [ -z "$built" ] || [ "$built" != "$actual" ]; then
    echo "::error::$name has SHA-256 $actual, but its build job made ${built:-nothing for $target}"
    exit 1
  fi
  if [ -f "$file.sha256" ] && [ "$(cut -d ' ' -f 1 "$file.sha256")" != "$actual" ]; then
    echo "::error::$name.sha256 doesn't match $name"
    exit 1
  fi
  n=$((n + 1))
done
if [ "$n" -lt "$want" ]; then
  echo "::error::$n archives in $dir, expected at least $want"
  exit 1
fi
echo "$n archives match their build jobs"
