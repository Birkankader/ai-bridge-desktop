#!/usr/bin/env bash
# Prepare locally by default; --publish commits only the release directory and
# pushes the website's main branch, triggering its existing Netlify build.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SITE="${1:-}"
MODE="${2:---prepare}"
RELEASE_PATH="public/plugins/ai-bridge"

# Gradle needs JDK 21. macOS does not register the JDKs bundled with JetBrains
# IDEs; use an existing one when JAVA_HOME was not explicitly configured.
if [[ -z "${JAVA_HOME:-}" && "$(uname -s)" == Darwin ]]; then
  registered_jdk="$(/usr/libexec/java_home -v 21 2>/dev/null || true)"
  for candidate in "$registered_jdk" \
    "/Applications/WebStorm.app/Contents/jbr/Contents/Home" \
    "/Applications/Android Studio.app/Contents/jbr/Contents/Home" \
    "/Applications/IntelliJ IDEA.app/Contents/jbr/Contents/Home"; do
    if [[ -f "$candidate/release" ]] && grep -Eq '^JAVA_VERSION="21(\.|\")' "$candidate/release"; then
      export JAVA_HOME="$candidate"
      break
    fi
  done
fi

if [[ -z "$SITE" || ( "$MODE" != "--prepare" && "$MODE" != "--publish" ) || $# -gt 2 ]]; then
  echo 'Usage: bash ./scripts/build.sh release-site <website-checkout> [--prepare|--publish]' >&2
  exit 1
fi
SITE="$(cd "$SITE" && pwd)"
if [[ ! -f "$SITE/netlify.toml" || ! -f "$SITE/package.json" ]]; then
  echo 'Expected the complete personel-website checkout, including netlify.toml.' >&2
  exit 1
fi
remote="$(git -C "$SITE" remote get-url origin)"
case "$remote" in
  https://github.com/Birkankader/personel-website.git|git@github.com:Birkankader/personel-website.git) ;;
  *) echo 'Website origin must be Birkankader/personel-website.' >&2; exit 1 ;;
esac
if [[ "$MODE" == "--publish" ]]; then
  [[ "$(git -C "$SITE" branch --show-current)" == main ]] || {
    echo 'Publish from the website main branch.' >&2; exit 1;
  }
  git -C "$SITE" fetch origin main
  [[ "$(git -C "$SITE" rev-parse HEAD)" == "$(git -C "$SITE" rev-parse origin/main)" ]] || {
    echo 'Website checkout must match origin/main before publishing. Sync it first.' >&2; exit 1;
  }
  if [[ -n "$(git -C "$SITE" status --porcelain -- . ":(exclude)$RELEASE_PATH")" ]]; then
    echo 'Website has unrelated changes; preserve them and use a clean checkout.' >&2
    exit 1
  fi
fi

bash "$ROOT/scripts/build.sh" dist
bash "$ROOT/scripts/build.sh" verify-plugin
bash "$ROOT/scripts/build.sh" source-zip
version="$(python3 -c 'import pathlib,re,sys; print(re.search(r"^pluginVersion=(.+)$", pathlib.Path(sys.argv[1]).read_text(), re.M).group(1))' "$ROOT/gradle.properties")"
python3 "$ROOT/distribution/plugin_repository.py" \
  --plugin "$ROOT/build/distributions/ai-bridge-$version.zip" \
  --source "$ROOT/dist/ai-bridge-$version-source.zip" \
  --output "$SITE/$RELEASE_PATH"

if [[ "$MODE" == "--publish" ]]; then
  # --sparse: a website checkout that leaves the plugin ZIPs out of its sparse
  # checkout would otherwise refuse to stage the new ones and stop here.
  git -C "$SITE" add --sparse -- "$RELEASE_PATH"
  if git -C "$SITE" diff --cached --quiet -- "$RELEASE_PATH"; then
    echo 'Release files already match; nothing to publish.'
    exit 0
  fi
  git -C "$SITE" commit --only -m "Publish AI Bridge plugin $version" -- "$RELEASE_PATH"
  git -C "$SITE" push origin HEAD:main
  echo 'Pushed release files. Netlify will build the complete site with its existing functions and environment.'
  echo 'Check the Netlify deploy result before announcing the release.'
else
  echo "Prepared release files in $SITE/$RELEASE_PATH"
  echo 'Production has not changed. Review the files, then use --publish to publish via Git.'
fi
