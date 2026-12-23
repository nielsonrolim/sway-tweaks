#!/usr/bin/env bash
# A versão dos pacotes, tirada do commit atual (HEAD). A workspace.package.version do Cargo.toml é a próxima versão
# a lançar, e o lançamento é a tag v<versão>:
#   - na tag: a própria versão (0.1.0; o .deb sai 0.1.0-1);
#   - fora dela, um snapshot abaixo do lançamento, que cresce com a data do commit (a do committer, em UTC):
#       Debian  0.1.0~git<AAAAMMDDhhmmss>.<sha7>   (o ~ fica antes do 0.1.0 no dpkg)
#       Arch    0.1.0git<AAAAMMDDhhmmss>.g<sha7>   (no vercmp do pacman, letras coladas ao número ficam antes dele)
# uso: packaging/version.sh [upstream|deb|arch]   (padrão: upstream, a versão do Debian sem a revisão)
#      packaging/version.sh changelog ARQUIVO     põe a entrada do snapshot no topo de um debian/changelog (uma cópia)
set -euo pipefail
root=$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)
version=$(awk -F'"' '/^\[workspace.package\]/ { found = 1 } found && /^version/ { print $2; exit }' "$root/Cargo.toml")
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "version: unexpected Cargo version: $version" >&2; exit 1; }
if [[ -n $(git -C "$root" tag --points-at HEAD "v$version" 2>/dev/null) ]]; then
  debian=$version arch=$version
else
  stamp=$(TZ=UTC git -C "$root" show -s --date=format-local:%Y%m%d%H%M%S --format=%cd HEAD)
  sha=$(git -C "$root" rev-parse --short=7 HEAD)
  debian=$version~git$stamp.$sha arch=${version}git$stamp.g$sha
fi
case ${1:-upstream} in
  upstream | deb) echo "$debian" ;;
  arch) echo "$arch" ;;
  changelog)
    file=${2:?usage: version.sh changelog FILE}
    [[ $debian == "$version" ]] && exit 0
    { printf 'sway-tweaks (%s-1) unstable; urgency=medium\n\n  * Snapshot of the repository.\n\n -- Nielson Rolim <nielsonrolim@users.noreply.github.com>  %s\n\n' \
        "$debian" "$(TZ=UTC git -C "$root" show -s --date=rfc2822 --format=%cd HEAD)"; cat "$file"; } > "$file.new"
    mv "$file.new" "$file" ;;
  *) echo "usage: version.sh [upstream|deb|arch|changelog FILE]" >&2; exit 2 ;;
esac
