#!/usr/bin/env bash
# O que o pacote leva, para o debian/rules e o PKGBUILD: a mesma árvore nos dois.
#   install-tree.sh DESTINO PASTA_DO_BINÁRIO     (a PASTA_DO_BINÁRIO é a do cargo, target/release)
#   install-tree.sh --sources                    os arquivos que o tarball de origem leva, além do Cargo
# O .desktop, o metainfo, o ícone e as traduções entram quando existem (data/, po/): o aplicativo os traz.
set -euo pipefail
root=$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)
if [[ ${1:-} == --sources ]]; then
  printf '%s\n' Cargo.toml Cargo.lock LICENSE sway-tweaks sway-tweaks-logic packaging/install-tree.sh packaging/man
  [[ -d $root/data ]] && echo data
  [[ -d $root/po ]] && echo po
  exit 0
fi
dest=${1:?usage: install-tree.sh DESTINO PASTA_DO_BINÁRIO}
bin=${2:?usage: install-tree.sh DESTINO PASTA_DO_BINÁRIO}
install -Dm755 "$bin/sway-tweaks" "$dest/usr/bin/sway-tweaks"
if [[ -d $root/data ]]; then
  for f in "$root"/data/*.desktop; do [[ -e $f ]] && install -Dm644 "$f" "$dest/usr/share/applications/$(basename "$f")"; done
  for f in "$root"/data/*.metainfo.xml; do [[ -e $f ]] && install -Dm644 "$f" "$dest/usr/share/metainfo/$(basename "$f")"; done
  for f in "$root"/data/icons/*.svg; do [[ -e $f ]] && install -Dm644 "$f" "$dest/usr/share/icons/hicolor/scalable/apps/$(basename "$f")"; done
fi
install -Dm644 "$root/packaging/man/sway-tweaks.1" "$dest/usr/share/man/man1/sway-tweaks.1"
# As traduções: um .po por língua em po/, compilado para o sway-tweaks.mo
if [[ -d $root/po ]]; then
  for po in "$root"/po/*.po; do
    [[ -e $po ]] || continue
    lang=$(basename "$po" .po)
    install -d "$dest/usr/share/locale/$lang/LC_MESSAGES"
    msgfmt -o "$dest/usr/share/locale/$lang/LC_MESSAGES/sway-tweaks.mo" "$po"
  done
fi
exit 0
