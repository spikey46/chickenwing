# ChickenWing - Nix package and development shell (Linux).
#   nix run github:spikey46/chickenwing
#   nix develop
# Nothing to bump here on a release: the version comes from package.json and the dependencies
# from the two lock files. `nix flake update` moves to a newer nixpkgs.
# SPDX-License-Identifier: GPL-3.0-or-later
{
  description = "A friendly SSH host manager on top of your system OpenSSH";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      inherit (nixpkgs) lib;
      eachSystem =
        f: lib.genAttrs [ "x86_64-linux" "aarch64-linux" ] (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = eachSystem (pkgs: rec {
        default = chickenwing;
        chickenwing = pkgs.rustPlatform.buildRustPackage {
          pname = "chickenwing";
          version = (lib.importJSON ./package.json).version;

          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.intersection (lib.fileset.fromSource (lib.cleanSource ./.)) (
              lib.fileset.unions [
                ./src
                ./src-tauri
                ./static
                ./CHANGELOG.md # shown under About
                ./package.json
                ./package-lock.json
                ./svelte.config.js
                ./tsconfig.json
                ./vite.config.js
              ]
            );
          };

          cargoRoot = "src-tauri";
          buildAndTestSubdir = "src-tauri";
          cargoLock.lockFile = ./src-tauri/Cargo.lock;

          npmDeps = pkgs.importNpmLock { npmRoot = ./.; };

          nativeBuildInputs = [
            pkgs.cargo-tauri.hook # builds the .deb and installs its files
            pkgs.importNpmLock.npmConfigHook
            pkgs.nodejs
            pkgs.pkg-config
            pkgs.wrapGAppsHook3
          ];

          buildInputs = [
            pkgs.dbus
            pkgs.glib-networking # https in the webview (the check for a new release)
            pkgs.librsvg
            pkgs.openssl
            pkgs.webkitgtk_4_1
          ];

          # updater files are for Windows and macOS, and need the signing key
          tauriBuildFlags = [ ''--config={"bundle":{"createUpdaterArtifacts":false}}'' ];

          # nixpkgs asks for its own AWS-LC (TLS); build the version in Cargo.lock, like the other releases
          preBuild = ''
            unset AWS_LC_SYS_USE_SYSTEM
          '';

          # the tests run in the regular Linux build; here they would compile everything twice
          doCheck = false;

          # suffix: the system's own ssh comes first, these are only a fallback
          preFixup = ''
            gappsWrapperArgs+=(--suffix PATH : ${
              lib.makeBinPath [
                pkgs.openssh
                pkgs.xdg-utils
              ]
            })
          '';

          meta = {
            description = "Friendly SSH host manager on top of your system OpenSSH";
            homepage = "https://github.com/spikey46/chickenwing";
            changelog = "https://github.com/spikey46/chickenwing/blob/main/CHANGELOG.md";
            license = lib.licenses.gpl3Plus;
            mainProgram = "chickenwing";
            platforms = lib.platforms.linux;
          };
        };
      });

      devShells = eachSystem (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.default ];
          packages = [
            pkgs.clippy
            pkgs.rust-analyzer
            pkgs.rustfmt
          ];
          # wrapGAppsHook3 only wraps the installed package, so `tauri dev` needs this for https
          GIO_EXTRA_MODULES = "${pkgs.glib-networking}/lib/gio/modules";
        };
      });

      formatter = eachSystem (pkgs: pkgs.nixfmt);
    };
}
