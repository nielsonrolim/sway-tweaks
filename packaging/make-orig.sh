#!/usr/bin/env bash
# O tarball de origem: o commit atual (git archive) com os crates copiados para vendor/ (cargo vendor) e o
# .cargo/config.toml que os usa, porque o OBS compila sem rede. Gera <pasta>/sway-tweaks_<versão>.orig.tar.xz.
# Usa o commit atual (HEAD), e não a árvore de trabalho: faça o commit antes. Só leva o que o build usa (--sources);
# o debian/ vai no .debian.tar, fora do tarball.
# uso: packaging/make-orig.sh [PASTA_DE_SAÍDA]
set -euo pipefail
root=$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)
out=${1:-$(dirname "$root")}
version=$("$root/packaging/version.sh")
name=sway-tweaks-$version
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git -C "$root" archive --format=tar --prefix=full/ HEAD | tar -x -C "$work"
"$work/full/packaging/install-tree.sh" --sources > "$work/list"
mkdir "$work/$name"
tar -C "$work/full" -c --verbatim-files-from -T "$work/list" | tar -x -C "$work/$name"
# O erro do cargo vendor fica num arquivo e sai na falha: só "sem config" não diz o porquê
(cd "$work/$name" && mkdir -p .cargo && cargo vendor --locked --versioned-dirs vendor > .cargo/config.toml 2> "$work/vendor.err") || {
  cat "$work/vendor.err" >&2; echo "make-orig: cargo vendor failed" >&2; exit 1; }
grep -q vendored-sources "$work/$name/.cargo/config.toml" || { cat "$work/vendor.err" >&2; echo "make-orig: cargo vendor wrote no config" >&2; exit 1; }
tar -C "$work" -cJf "$out/sway-tweaks_$version.orig.tar.xz" "$name"
echo "$out/sway-tweaks_$version.orig.tar.xz"
