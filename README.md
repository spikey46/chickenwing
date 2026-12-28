<img src="assets/wing.png" width="96" align="right" alt="ChickenWing logo">

# ChickenWing 🍗

A friendly, open-source SSH host manager: a dashboard of your servers by group, search, and terminal tabs —
running **your own system OpenSSH** underneath.

Most graphical SSH clients ship their own SSH implementation, so `~/.ssh/config`, OpenSSH certificates,
`ProxyJump`, agents and FIDO keys work only partly. ChickenWing does not talk SSH itself: each tab runs `ssh` in a
pseudo-terminal, so whatever works in your terminal works here.

![ChickenWing host dashboard with example servers](assets/screenshots/dashboard.png)

*Host dashboard in dark mode, shown with fictional demo hosts.*

<details>
<summary>WireGuard VPN management</summary>

![ChickenWing WireGuard VPN list with demonstration tunnels](assets/screenshots/vpn.png)

![ChickenWing WireGuard tunnel settings](assets/screenshots/vpn-details.png)

*VPN states, endpoints and traffic are simulated for this demonstration.*

</details>

## Features

- Host dashboard: groups in the sidebar, cards per host, colour per group
- Left bar with the groups: open, close or pin it, also while connected (`Ctrl+Shift+L`). Tick *Show hosts* to connect straight from it
- Instant search over name, address, user, tags and group (`Ctrl+Shift+K`, `Enter` connects to the first match)
- Terminal tabs (xterm.js), local shell tab (`Ctrl+Shift+T`), close with `Ctrl+Shift+W`, cycle with `Ctrl+Tab`
- Add / edit / delete hosts; user and port are optional overrides — empty means *let `~/.ssh/config` decide*
- Extra ssh arguments per host (e.g. `-J bastion`), with a preview of the exact command
- Import from `~/.ssh/config` or any other OpenSSH config file (concrete `Host` entries; hosts from another file connect with `-F`)
- Import from CSV with a header row: an address column (`Hostname`, `Host`, `Address` or `IP`) and optional `Label`/`Name`, `Group`/`Folder` (`A/B` nests), `Port`, `User`, `Tags`; `,` or `;` separated. A Termius export works as is
- Files over SFTP beside the terminal (`Ctrl+Shift+F`): browse, upload and download files and folders (also by dropping them on the pane), rename, delete
- Snippets: commands you type often, picked in a terminal with `Ctrl+Shift+P`
- Port forwarding (local, remote, SOCKS) in the background, switched on and off in the app
- WireGuard inside the app, for the sessions you pick only; also with several peers and together with jump hosts
- Sync between your own computers over WebDAV (Nextcloud and others) or a git repository, encrypted with your passphrase. Saved passwords and VPN keys are not synced
- Export to `~/.ssh/config`: your hosts work with plain `ssh name` too. They go to a file of their own, with one `Include` line in your config
- Export hosts, groups and saved logins to one JSON file and import it on another machine (passwords stay in the OS keyring and are not exported)
- Optional [ChickenWing Server](https://github.com/spikey46/chickenwing-server): shared hosts for a team, with permissions per person. In the app you pick your own login for them, they stay usable offline, you can change and delete them from the app when you have the permission to, and passwords and keys never leave your computer. Without a server the app works as before
- Hosts stored as plain JSON in `~/.config/chickenwing/hosts.json` (one `.bak` kept)

### Chicken glossary

| In the app | What it is |
|---|---|
| 🐔 **Coop** | one tab with several SSH sessions side by side (split panes, drag the dividers) |
| 🐣 **Hatch right / below** | split the focused pane right or down (`Ctrl+Shift+D` / `Ctrl+Shift+S`) |
| **Flock** | a tab group: several hosts opened together under one coloured chip |
| 🐔 **Bring a tab in** | right-click a tab: move another open tab into it as a split, still connected; ⇱ on a pane pops it back out into its own tab |
| 📢 **Cluck to all** | type into every pane of a Coop at once (`Ctrl+Shift+B`) |
| **flew the coop** | the session ended (Enter closes the tab; a clean exit closes it by itself) |

Also: saved logins (user, key, password kept in the system keyring and typed in once at the first password prompt), group login defaults (user, port, `-i` key, `-J` jump host) inherited by hosts, multi-select with Ctrl/Shift, right-click menus with undo, day/night theme.

## Roadmap

See [TODO.md](TODO.md).

## Install

| System | How |
|---|---|
| Debian, Ubuntu | `.deb` from [Releases](https://github.com/spikey46/chickenwing/releases/latest) |
| Fedora, openSUSE | `.rpm` from [Releases](https://github.com/spikey46/chickenwing/releases/latest) |
| Any Linux | `.AppImage` or `.flatpak` from [Releases](https://github.com/spikey46/chickenwing/releases/latest), see [AppImage and Flatpak](#appimage-and-flatpak) |
| NixOS, or Nix on Linux | `nix run github:spikey46/chickenwing`, see [Nix](#nix) |
| Windows | `-setup.exe` from [Releases](https://github.com/spikey46/chickenwing/releases/latest) |
| macOS (Apple Silicon and Intel) | `.dmg` from [Releases](https://github.com/spikey46/chickenwing/releases/latest), see [macOS](#macos) |

### AppImage and Flatpak

The AppImage runs without installing: `chmod +x ChickenWing_*.AppImage`, then start it. It uses the `ssh` of your system.

```sh
flatpak install --user ./ChickenWing_*_x86_64.flatpak
```

The Flatpak runs in a sandbox: it brings its own OpenSSH and git, and sees `~/.ssh`, your ssh-agent and the Downloads
folder, but no other files. A local terminal tab is a shell inside that sandbox. For the full use of your system choose
one of the other packages.

### Nix

There is no Nix file among the release downloads: Nix takes ChickenWing straight from this repository and builds it,
so the first time takes a while. [Flakes](https://wiki.nixos.org/wiki/Flakes) have to be enabled.

```sh
nix run github:spikey46/chickenwing                # try it without installing
nix profile install github:spikey46/chickenwing    # install it
nix profile upgrade chickenwing                    # update it later
```

This follows the `main` branch. For one particular release (0.4.9 or newer), add its tag:

```sh
nix run github:spikey46/chickenwing/v0.5.0
```

On NixOS, in the `flake.nix` of your system:

```nix
{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  inputs.chickenwing.url = "github:spikey46/chickenwing";

  outputs = { nixpkgs, chickenwing, ... }: {
    nixosConfigurations.my-computer = nixpkgs.lib.nixosSystem {
      modules = [
        ./configuration.nix
        { environment.systemPackages = [ chickenwing.packages.x86_64-linux.default ]; }
        { services.gnome.gnome-keyring.enable = true; } # for saved passwords; not needed with KWallet
      ];
    };
  };
}
```

### macOS

The macOS build is not signed with an Apple Developer certificate, so macOS refuses it at first
("damaged" or "unidentified developer"). After dragging it to Applications, run once:

```sh
xattr -dr com.apple.quarantine /Applications/ChickenWing.app
```

## Build

Requirements: Rust (stable), Node.js 20+, and the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/)
(on Fedora: `webkit2gtk4.1-devel openssl-devel`).

```sh
npm install
npm run tauri dev      # run in development
npm run tauri build    # release build + packages
```

With Nix, `nix develop` opens a shell with all of the requirements, and `nix build` builds the package.

## Made with AI

Yes, absolutely. ChickenWing is 100 % vibecoded: written with AI, steered by a human with opinions about SSH clients.

Why? Because we flocking can. 🐔

## Licence

GPL-3.0-or-later. See [LICENSE](LICENSE).
