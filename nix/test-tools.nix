# Bitcoin Core and Fulcrum for the live tests (SPEC.md 3.8). They are never shipped.
# The hash pins both to exact versions: Bitcoin Core 32.1 and Fulcrum 2.1.4.
#
#   nix-build nix/test-tools.nix --no-out-link   # prints the folder that holds bin/
let
  pkgs = import (fetchTarball {
    url = "https://releases.nixos.org/nixpkgs/nixpkgs-27.05pre1153658.f4b8fa8a823e/nixexprs.tar.xz";
    sha256 = "01md1b102l0p4r6bw922p0bjdqcrrajd978q1mcnh538mb6lcqxw";
  }) { };
in
pkgs.buildEnv {
  name = "utxo-privacy-score-test-tools";
  paths = [
    pkgs.bitcoind
    pkgs.fulcrum
  ];
  pathsToLink = [ "/bin" ];
}
