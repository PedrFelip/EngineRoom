{
  description = "EngineRoom: revisão local de partidas de xadrez com Stockfish";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      engineroom = pkgs.callPackage ./nix/package.nix { };
    in
    {
      packages.${system} = {
        inherit engineroom;
        default = engineroom;
      };

      overlays.default = final: _prev: {
        engineroom = final.callPackage ./nix/package.nix { };
      };

      formatter.${system} = pkgs.nixfmt;
    };
}
