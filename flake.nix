{
  description = "mneme ebook library manager";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
  outputs = { self, nixpkgs }:
    let systems = [ "x86_64-linux" "aarch64-linux" ];
    in nixpkgs.lib.genAttrs systems (system:
      let pkgs = import nixpkgs { inherit system; };
          rust = pkgs.rust-bin.stable.latest.default.override { extensions = [ "rust-src" "rust-analyzer" ]; };
      in {
        packages.default = pkgs.rustPlatform.buildRustPackage {
          pname = "mneme"; version = "0.1.0"; src = ./.;
          cargoLock.lockFile = ./Cargo.lock;
          nativeBuildInputs = [ pkgs.pkg-config ];
        };
        apps.default = { type = "app"; program = "${self.packages.${system}.default}/bin/mneme"; };
        devShells.default = pkgs.mkShell {
          packages = [ rust pkgs.cargo pkgs.rustfmt pkgs.clippy pkgs.rust-analyzer pkgs.pkg-config pkgs.git pkgs.cacert ];
          RUST_BACKTRACE = "1";
        };
      });
}
