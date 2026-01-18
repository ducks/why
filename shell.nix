{ pkgs ? import <nixpkgs> {} }:

pkgs.mkShell {
  buildInputs = with pkgs; [
    rustc
    cargo
    rust-analyzer
    clippy
    rustfmt
    pkg-config
    openssl
  ];

  shellHook = ''
    echo "why - understand your code's history"
    echo "====================================="
    echo ""
    echo "Commands:"
    echo "  cargo build    - Build the project"
    echo "  cargo run      - Run why"
    echo "  cargo test     - Run tests"
    echo ""
  '';

  RUST_BACKTRACE = 1;
}
