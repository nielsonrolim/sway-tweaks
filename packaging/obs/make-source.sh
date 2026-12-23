#!/usr/bin/env bash
# O pacote-fonte do OBS a partir do commit atual (HEAD), em SAÍDA/sway-tweaks:
#   - sway-tweaks_<versão>.orig.tar.xz: o make-orig.sh, com os crates em vendor/ (o OBS compila sem rede);
#   - sway-tweaks_<versão>-1.dsc e .debian.tar.xz: o debian/ com a entrada do snapshot no changelog (Debian 13 e
#     Ubuntu 26.04);
#   - PKGBUILD: o packaging/arch/PKGBUILD com a mesma fonte (packaging/obs/pkgbuild.py).
# Precisa de git, cargo (o cargo vendor baixa os crates), dpkg-source, xz e python3. Depois, o envio ao OBS precisa
# do OK do usuário: este script não envia nada.
# uso: packaging/obs/make-source.sh SAÍDA
set -euo pipefail
root=$(cd "$(dirname "$(readlink -f "$0")")/../.." && pwd)
base=$(mkdir -p "${1:?uso: make-source.sh SAÍDA}" && cd "$1" && pwd)
[[ -z $(find "$base" -mindepth 1 -maxdepth 1 -print -quit) ]] || { echo "make-source: $base is not empty" >&2; exit 1; }
out=$base/sway-tweaks
mkdir "$out"
upstream=$("$root/packaging/version.sh")
arch=$("$root/packaging/version.sh" arch)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
"$root/packaging/make-orig.sh" "$work" >/dev/null
tarball=$work/sway-tweaks_$upstream.orig.tar.xz
tar -xJf "$tarball" -C "$work"
git -C "$root" archive --format=tar HEAD debian | tar -x -C "$work/sway-tweaks-$upstream"
"$root/packaging/version.sh" changelog "$work/sway-tweaks-$upstream/debian/changelog"
(cd "$work" && dpkg-source --build "sway-tweaks-$upstream" >/dev/null)
git -C "$root" archive --format=tar HEAD packaging/arch | tar -x -C "$work"
python3 "$root/packaging/obs/pkgbuild.py" "$work/packaging/arch/PKGBUILD" "$arch" "$tarball" > "$out/PKGBUILD"
mv "$tarball" "$work"/sway-tweaks_"$upstream"-1.dsc "$work"/sway-tweaks_"$upstream"-1.debian.tar.xz "$out/"
ls -- "$out"
