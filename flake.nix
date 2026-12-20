{
  description = "CPU, memory, disk and network charts for a text screen";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      manifest = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package;
    in
    {
      packages = nixpkgs.lib.genAttrs systems (system:
        let pkgs = nixpkgs.legacyPackages.${system}; in {
          default = pkgs.rustPlatform.buildRustPackage {
            pname = manifest.name;
            inherit (manifest) version;
            src = self;
            cargoLock.lockFile = ./Cargo.lock;
            meta = {
              inherit (manifest) description;
              homepage = manifest.repository;
              license = pkgs.lib.licenses.mit;
              mainProgram = "quadtop";
              platforms = pkgs.lib.platforms.linux;
            };
          };
        });
    };
}
