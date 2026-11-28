# SPDX-License-Identifier: MIT OR Apache-2.0
{
  description = "cygg: gateway failover for routed networks in a Yggdrasil-ng mesh";

  # the same nixpkgs revision the mesh repository (nixnet) pins
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/e2587caef70cea85dd97d7daab492899902dbf5d";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = nixpkgs.lib.genAttrs systems;
    in
    {
      packages = forAll (system:
        let pkgs = nixpkgs.legacyPackages.${system}; in
        {
          default = pkgs.rustPlatform.buildRustPackage {
            pname = "cygg";
            version = "0.1.0";
            src = self;
            cargoLock.lockFile = ./Cargo.lock;
            meta = {
              description = "Gateway failover agent for routed networks in a Yggdrasil-ng mesh";
              license = [ pkgs.lib.licenses.mit pkgs.lib.licenses.asl20 ];
              mainProgram = "cygg";
            };
          };
        });
    };
}
