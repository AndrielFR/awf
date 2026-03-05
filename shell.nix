{
  pkgs,
  rustToolchain,
  ...
}:
pkgs.stdenv.mkDerivation rec {
  name = "awf-dev";

  # Compile time dependencies
  nativeBuildInputs = with pkgs; [
    # Rust
    rustToolchain

    # GTK
    gtk4
    gdk-pixbuf
    wrapGAppsHook4
    gobject-introspection

    # Others
    openssl
    wayland
    pkg-config
    libxkbcommon
    vulkan-loader
    rustPlatform.bindgenHook
  ];

  # Rust variables
  RUST_BACKTRACE = "full";
  RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";

  # Compiler LD variables
  LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (
    nativeBuildInputs
    ++ [
      pkgs.llvmPackages.llvm
    ]
  );
}
