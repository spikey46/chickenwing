# Changelog

What changed in each release of ChickenWing. The app shows this list under About.

## 0.5.0 - 2026-12-28

- Files over SFTP, beside the terminal (Ctrl+Shift+F) or in a tab: browse, upload and download files and folders, also by dropping them on the pane, rename and delete
- Snippets: commands you type often, picked in a terminal with Ctrl+Shift+P; with Cluck to all they go to every pane
- Port forwarding in the background: local, remote and SOCKS, switched on and off in the left bar
- Sync between your own computers over WebDAV or git, encrypted with your passphrase
- Export to ~/.ssh/config, so your hosts work with plain ssh too
- VPN: an on/off switch for this computer. When it is off, for example at work, its hosts are connected to directly
- VPN: works together with jump hosts, and with configs that have more than one peer
- Shared hosts can be changed, moved and deleted from the app, when the server allows it
- Shared snippets and port forwardings from the server show up beside your own. Shared snippets are only typed, never run by themselves
- Linux: AppImage and Flatpak
- Windows: the local terminal opens PowerShell

## 0.4.9 - 2026-12-27

- Nix package for Linux: `nix run github:spikey46/chickenwing`. Nothing else changed, on any system

## 0.4.8 - 2026-12-27

- Fix: a VPN session whose server stopped answering stayed open and kept the VPN on. It now ends by itself after 3 minutes without an answer, and the unused VPN closes a minute later. Quiet sessions stay open, and time asleep does not count

## 0.4.7 - 2026-12-25

- WireGuard inside ChickenWing: import a .conf under VPNs and pick the VPN on a host or a group. Only those sessions go through it; the rest of the computer does not use it and nothing is installed in the system
- VPN status (connected, sessions, traffic), disconnect, and a mark on the host cards; an unused VPN closes by itself after a minute
- About, with the version and this list of changes
- Not yet: a VPN together with a jump host, and configs with more than one peer

## 0.4.6 - 2026-12-25

- Add a host straight to the server: "Save to" in New host
- Sync button on the server in the left bar
- Left bar with a server: two sources, This computer and the server, each foldable and selectable
- Shared groups and hosts only offer what works on them: your login, add on the server, copy here
- "Connect to server" is offered again, now that the server is public
- macOS releases carry the in-app update archive
- Fix: a connected host card collapsed into a small box

## 0.4.5 - 2026-12-23

- Optional ChickenWing Server: sign in and sync shared hosts and groups, with an offline copy
- Left bar: open, close or pin it on every tab, including connected ones (Ctrl+Shift+L)
- Left bar: "Show hosts" to connect straight from the groups, with a search and "open beside"

## 0.4.4 - 2026-12-23

- In-app update on Windows and macOS
- macOS: universal .dmg (Apple Silicon and Intel), saved passwords in the Keychain
- Linux software centres show the logo, category and homepage

## 0.4.3 - 2026-12-23

- Import preview: hosts found in a file are listed to filter, pick and put in a group before anything is added
- Import from any CSV host list, not only a Termius export
- Bring an open tab into another as a split, or pop a pane out into its own tab, without reconnecting

## 0.4.2 - 2026-12-23

- Import any SSH config file; its hosts connect with `-F <file>`

## 0.4.1 - 2026-12-23

- Tells you when a newer release is out
- Windows setup, and saved passwords in the Windows Credential Manager
- Rubber band: drag over the dashboard to pick every host card the box touches

## 0.4.0 - 2026-12-23

- First public release: groups and hosts on top of your system OpenSSH, saved logins in the system keyring, tabs and split panes, light and dark theme
