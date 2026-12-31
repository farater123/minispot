#!/usr/bin/env bash
# Verify that the repository and release artifacts contain no private data,
# secrets, downloaded music or bundled yt-dlp.
#
# Usage: scripts/check-release.sh [artifact-dir ...]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

fail=0
err() {
  echo "check-release: ERROR: $*" >&2
  fail=1
}

# 1. Files that must never be tracked by git.
if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  tracked="$(git ls-files)"
  forbidden_tracked="$(printf '%s\n' "$tracked" | grep -E \
    '(^|/)(library|cache|dist)/|(^|/)(config\.toml|user_data\.json|categories\.json|ai_cache\.json|recs\.json|index\.json|\.sync_state\.json)$|(^|/)session(\.bak|\.session|\.session-journal|-[^/]*)?$|\.session(-journal)?$|\.log(\.[0-9]+)?$|\.(mp3|m4a|flac|ogg|opus|wav|aac)$|(^|/)yt-dlp(\.exe)?$' \
    || true)"
  if [ -n "$forbidden_tracked" ]; then
    err "private/runtime files are tracked by git:"
    printf '%s\n' "$forbidden_tracked" >&2
  fi
fi

# 2. Secrets in tracked text files (examples use obvious placeholders).
if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  secret_hits="$(git grep -nEI \
    'tc_live_[A-Za-z0-9]{12,}|sk-[A-Za-z0-9]{20,}|ghp_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}' \
    -- . ':!Cargo.lock' ':!scripts/check-release.sh' || true)"
  if [ -n "$secret_hits" ]; then
    err "possible secret found in tracked files:"
    printf '%s\n' "$secret_hits" >&2
  fi
fi

# 3. config.example.toml must contain placeholders only.
if [ ! -f config.example.toml ]; then
  err "config.example.toml is missing"
else
  if grep -Eq '^[[:space:]]*api_hash[[:space:]]*=[[:space:]]*"[0-9a-fA-F]{32}"' config.example.toml; then
    err "config.example.toml contains a real-looking api_hash"
  fi
  if grep -Eq '^[[:space:]]*api_key[[:space:]]*=[[:space:]]*"[^"]+"' config.example.toml; then
    err "config.example.toml contains an inline api_key (use api_key_env or a placeholder comment)"
  fi
  if grep -Eq 'tc_live_[A-Za-z0-9]{12,}|sk-[A-Za-z0-9]{20,}' config.example.toml; then
    err "config.example.toml contains a real-looking API key"
  fi
fi

# 4. Required public docs.
for doc in LICENSE README.md README.en.md PRIVACY.md DISCLAIMER.md FAQ.md CHANGELOG.md config.example.toml; do
  [ -f "$doc" ] || err "required file is missing: $doc"
done

# 5. Release artifacts passed on the command line.
for artifact in "$@"; do
  if [ ! -e "$artifact" ]; then
    err "artifact does not exist: $artifact"
    continue
  fi
  bad="$(find "$artifact" \( \
      -name 'config.toml' -o -name 'user_data.json' -o -name 'categories.json' \
      -o -name 'ai_cache.json' -o -name 'recs.json' -o -name 'index.json' \
      -o -name '.sync_state.json' -o -name 'session' -o -name 'session*' \
      -o -name '*.session' -o -name '*.log' -o -name '*.log.*' \
      -o -name '*.mp3' -o -name '*.m4a' -o -name '*.flac' -o -name '*.ogg' \
      -o -name '*.opus' -o -name '*.wav' -o -name '*.aac' -o -name '*.part' \
      -o -name 'yt-dlp' -o -name 'yt-dlp.exe' -o -name 'library' -o -name 'cache' \
      -o -name '.env' -o -name '.env.*' \
    \) -print | head -20 || true)"
  if [ -n "$bad" ]; then
    err "artifact $artifact contains forbidden files:"
    printf '%s\n' "$bad" >&2
  fi
  # Android APK: inspect the archive contents and size limit.
  if [ -f "$artifact" ] && [ "${artifact##*.}" = "apk" ]; then
    size="$(stat -c%s "$artifact" 2>/dev/null || stat -f%z "$artifact")"
    if [ "$size" -gt $((80 * 1024 * 1024)) ]; then
      err "APK $artifact is larger than 80 MB ($size bytes)"
    fi
    apk_bad="$(unzip -l "$artifact" 2>/dev/null | grep -Ei \
      '(^|/)(config\.toml|user_data\.json|session\.db|library/|cache/)|(^|/)[^/]+\.(mp3|m4a|flac|ogg|opus|wav|aac)$' \
      || true)"
    if [ -n "$apk_bad" ]; then
      err "APK $artifact contains forbidden entries:"
      printf '%s\n' "$apk_bad" >&2
    fi
  fi
done

if [ "$fail" -ne 0 ]; then
  exit 1
fi
echo "check-release: OK — no secrets, private data, music or bundled yt-dlp found"
