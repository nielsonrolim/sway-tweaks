# Sway Tweaks

[English](README.md)

O Sway Tweaks muda os ajustes do gerenciador de janelas [Sway](https://swaywm.org) numa janela, e aplica cada
mudança na hora. Ele funciona em qualquer Sway, com ou sem o [Swaydesk](https://github.com/nielsonrolim/swaydesk).

- **Janelas e bordas:** o estilo e a espessura da borda, as bordas escondidas nas beiradas da tela, as cores.
- **Espaçamentos** entre as janelas e nas beiradas da tela.
- **Foco e mouse:** o foco segue o mouse, o cursor que acompanha o foco, a tecla para mover janelas.
- **Áreas de trabalho e layout:** o layout das áreas novas, o vai e volta, as janelas que abrem flutuando, e a
  organização automática (com o [autotiling](https://github.com/nwg-piotr/autotiling), quando ele está instalado).

## Como ele grava

O Sway Tweaks grava só no arquivo dele, `~/.config/sway/config.d/40-sway-tweaks.conf`, e o Sway confere o config
inteiro com ele antes de gravar. Ele nunca reescreve o seu config. As linhas que você escreve à mão num arquivo lido
depois sempre valem mais, e o app mostra onde elas estão.

Quando o seu config não lê a pasta `~/.config/sway/config.d`, o app oferece acrescentar uma linha no fim dele,
`include ~/.config/sway/config.d/*`. Se você disser não, ele só mostra a linha, para você acrescentar.

## Compilação

Rust 1.85 ou mais novo, GTK 4.14 ou mais novo e o gettext:

    cargo build --release

A pasta `debian/` e o `packaging/arch/PKGBUILD` fazem os pacotes do Debian 13, do Ubuntu 26.04 e do Arch.

## Licença

MIT, veja o [LICENSE](LICENSE).
