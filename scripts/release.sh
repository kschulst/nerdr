#!/bin/sh
# Lager en release fra main: øker versjonen, committer, tagger og pusher.
# release.yml bygger og publiserer når taggen er pushet.
#
#   scripts/release.sh patch|minor [--samme-kjerne]
#
# Kratene under core/ får den nye versjonen bare når core/ er endret siden
# forrige release, så nerdr ikke ber om nerdr oppgrader uten grunn. Tester og
# dokumentasjon i core/ teller ikke.
# --samme-kjerne lar den stå når endringen i core/ ikke gjør noe med kjernen
# som kjører.
# Notatene lages av commit-emnene og åpnes i $EDITOR før noe pushes.
set -eu
rot=$(cd "$(dirname "$0")/.." && pwd)
git() { command git -C "$rot" "$@"; }
feil() { echo "release: $*" >&2; exit 1; }

case ${1:-} in
  patch | minor) del=$1 ;;
  *) feil "bruk: scripts/release.sh patch|minor [--samme-kjerne]" ;;
esac
samme_kjerne=
case ${2:-} in
  "") ;;
  --samme-kjerne) samme_kjerne=1 ;;
  *) feil "ukjent valg: $2" ;;
esac

[ "$(git rev-parse --abbrev-ref HEAD)" = main ] || feil "stå på main"
if ! git diff --quiet || ! git diff --cached --quiet; then feil "det er endringer som ikke er committet"; fi
git fetch -q origin main --tags
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || feil "main er ikke lik origin/main"

forrige=$(git describe --tags --abbrev=0 --match 'v*')
gammel=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$rot/Cargo.toml" | head -n 1)
[ "v$gammel" = "$forrige" ] || feil "Cargo.toml har $gammel, men siste tag er $forrige"
ny=$(echo "$gammel" | awk -F. -v del="$del" '{ if (del == "minor") print $1 "." $2 + 1 ".0"; else print $1 "." $2 "." $3 + 1 }')

# Hver fil har én versjon i starten av en linje. -i.bak virker med både BSD og GNU sed.
sett_versjon() {
  sed -i.bak "s/^version = \".*\"$/version = \"$ny\"/" "$1" && rm "$1.bak"
}
sett_versjon "$rot/Cargo.toml"
# Claude Code henter pluginen på nytt når versjonen endres, så skillen kommer med releasen.
plugin=$rot/plugin/.claude-plugin/plugin.json
sed -i.bak "s/^  \"version\": \".*\",$/  \"version\": \"$ny\",/" "$plugin" && rm "$plugin.bak"
kjernen=uendret
if [ -z "$samme_kjerne" ] && ! git diff --quiet "$forrige" HEAD -- core/ \
  ':(exclude,glob)core/crates/*/tests/**' ':(exclude)core/docs' ':(exclude)core/CLAUDE.md'; then
  kjernen=$ny
  for fil in "$rot"/core/crates/*/Cargo.toml; do sett_versjon "$fil"; done
fi
cp "$rot/core/schema/openrpc.json" "$rot/core/schema/released.openrpc.json"
cargo update -q -w --manifest-path "$rot/Cargo.toml"

notater=$(mktemp)
trap 'rm -f "$notater"' EXIT
{
  echo "**Nytt**"
  echo
  git log --format='- %s' --no-merges "$forrige"..HEAD | grep -v '^- Versjon '
  echo
  echo "# Notatene til v$ny. Sorter under **Nytt**, **Endret** og **Rettet**,"
  echo "# og stryk det som ikke angår den som bruker nerdr. Linjer med # tas ikke med."
  echo "# Kjernen: $kjernen. Lagre en tom fil for å avbryte."
} > "$notater"
${EDITOR:-vi} "$notater"
if ! grep -q '^[^#[:space:]]' "$notater"; then
  git checkout -q -- Cargo.toml Cargo.lock core/ plugin/
  feil "ingen notater, så ingenting er endret"
fi

git add Cargo.toml Cargo.lock core/ plugin/
git commit -q -m "Versjon $ny"
git tag -a "v$ny" --cleanup=strip -F "$notater"
echo
git show --stat --format='%s' HEAD
printf 'Pushe main og v%s? [j/N] ' "$ny"
read -r svar
case $svar in
  j | J | ja)
    git push --atomic origin main "v$ny"
    echo "v$ny er pushet. release.yml bygger den: https://github.com/nicolayro/nerdr/actions"
    ;;
  *)
    echo "Ikke pushet. Angre med: git -C $rot tag -d v$ny && git -C $rot reset --hard HEAD~1"
    ;;
esac
