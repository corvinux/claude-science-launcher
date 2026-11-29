{
  description = "Claude Science Launcher: single-binary GUI/CLI launcher for remote Claude Science over SSH";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        # macOS: Nix-installed programs carry no quarantine flag, so Gatekeeper does not block
        # the unsigned launcher (unlike the downloaded .dmg).
        "aarch64-darwin"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
      cargoToml = nixpkgs.lib.importTOML ./Cargo.toml;

      # winit, wgpu/glow and arboard load these with dlopen at runtime, so they never appear in the
      # binary's RPATH. Without them the GUI panics at start-up (e.g. missing libxkbcommon-x11).
      runtimeLibs =
        pkgs: with pkgs; [
          wayland
          libxkbcommon
          vulkan-loader
          libGL
          libx11
          libxcursor
          libxi
          libxrandr
        ];
    in
    {
      packages = forAllSystems (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = cargoToml.package.name;
          inherit (cargoToml.package) version;

          src = pkgs.lib.cleanSourceWith {
            src = ./.;
            filter =
              path: type:
              let
                name = baseNameOf path;
              in
              !(builtins.elem name [
                "target"
                ".jj"
                ".git"
                "ci"
                "result"
              ]);
          };
          cargoLock.lockFile = ./Cargo.lock;

          nativeBuildInputs =
            with pkgs;
            [ pkg-config ]
            ++ lib.optionals stdenv.hostPlatform.isLinux [
              makeWrapper
              wrapGAppsHook3 # GTK3 file dialog (rfd): GSettings schemas, icons
            ];
          buildInputs = pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux (
            [ pkgs.gtk3 ] ++ runtimeLibs pkgs
          );

          # Wrapping is done once, below, together with the GApps environment. xdg-utils is a
          # fallback (suffix) for opening URLs and finding the default browser to focus it.
          dontWrapGApps = true;
          postFixup = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
            wrapProgram $out/bin/claude-science-launcher \
              "''${gappsWrapperArgs[@]}" \
              --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath (runtimeLibs pkgs)} \
              --suffix PATH : ${pkgs.lib.makeBinPath [ pkgs.xdg-utils ]}
          '';

          postInstall = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
            install -Dm644 packaging/linux/claude-science-launcher.desktop \
              $out/share/applications/claude-science-launcher.desktop
            install -Dm644 resources/claude-science-launcher.svg \
              $out/share/icons/hicolor/scalable/apps/claude-science-launcher.svg
          '';

          meta = {
            description = cargoToml.package.description;
            license = with pkgs.lib.licenses; [
              mit
              asl20
            ];
            mainProgram = "claude-science-launcher";
            platforms = systems;
          };
        };
      });

      apps = forAllSystems (pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.default}/bin/claude-science-launcher";
        };
      });

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.default ];
          packages = with pkgs; [
            rust-analyzer
            clippy
            rustfmt
          ];
          LD_LIBRARY_PATH = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux (
            pkgs.lib.makeLibraryPath (runtimeLibs pkgs)
          );
        };
      });
    };
}
