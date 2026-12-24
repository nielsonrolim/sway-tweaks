# Sway Tweaks

[Português](README.pt-BR.md)

Sway Tweaks changes the settings of the [Sway](https://swaywm.org) window manager in a window, and applies each
change at once. It works on any Sway, with or without [Swaydesk](https://github.com/nielsonrolim/swaydesk).

- **Windows and borders:** border style and width, hidden edge borders, border colours, opacity of app windows.
- **Gaps** between windows and at the screen edges.
- **Focus and mouse:** focus follows the mouse, mouse warping, the key to move windows.
- **Workspaces and layout:** the layout of new workspaces, back and forth, windows that open floating, and
  automatic tiling (with [autotiling](https://github.com/nwg-piotr/autotiling), when it is installed, and a main
  and stack arrangement with `swaydesk-main-stack` from [Swaydesk](https://swaydesk.org)),
  in every workspace or only in the ones you choose.
- **Keyboard:** what Caps Lock does and the Compose key. Without Swaydesk's Settings, also the layouts and the repeat.
- **Mouse and touchpad:** scrolling, acceleration, taps, hiding the pointer.
- **Shortcuts:** keys that open an app or run a command.
- **Bar:** position, colours, font and workspace buttons of Sway's own bar.

## How it saves

Sway Tweaks writes only its own file, `~/.config/sway/config.d/40-sway-tweaks.conf`, and Sway checks that
file before it is saved. It never rewrites your config. Lines you write by hand in a file read later
always win, and the app shows where they are.

When your config doesn't read `~/.config/sway/config.d`, the app offers to add one line at its end,
`include ~/.config/sway/config.d/*`. If you say no, it only shows the line, for you to add yourself.

## Building

Rust 1.85 or newer, GTK 4.14 or newer and gettext:

    cargo build --release

The `debian/` folder and `packaging/arch/PKGBUILD` build the Debian 13, Ubuntu 26.04 and Arch packages.

## License

MIT, see [LICENSE](LICENSE).
