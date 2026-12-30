{
  lib,
  rustPlatform,
  callPackage,
  pkg-config,
  cmake,
  copyDesktopItems,
  makeDesktopItem,
  alsa-lib,
  fontconfig,
  libxkbcommon,
  vulkan-loader,
  wayland,
  libx11,
  libxcb,
  libxcursor,
  libxi,
  libxrandr,
}:

let
  root = ../.;
  stockfish = callPackage ./stockfish.nix { };
  # winit, wgpu and fontconfig open these with dlopen, so the linker never
  # records them in the executable.
  runtimeLibraries = [
    fontconfig.lib
    libxkbcommon
    vulkan-loader
    wayland
    libx11
    libxcb
    libxcursor
    libxi
    libxrandr
  ];
in
rustPlatform.buildRustPackage {
  pname = "engineroom";
  # Release Please bumps Cargo.toml; nothing here needs to follow it.
  inherit ((lib.importTOML (root + "/Cargo.toml")).package) version;

  src = lib.fileset.toSource {
    inherit root;
    fileset = lib.fileset.unions [
      (root + "/Cargo.toml")
      (root + "/Cargo.lock")
      (root + "/crates")
      (root + "/assets")
      (root + "/docs/brand")
      (root + "/LICENSE")
      (root + "/RUNE-LICENSE.txt")
      (root + "/THIRD_PARTY_NOTICES.md")
    ];
  };

  cargoLock = {
    lockFile = root + "/Cargo.lock";
    # Git dependencies are already pinned by commit in Cargo.lock.
    allowBuiltinFetchGit = true;
  };

  cargoBuildFlags = [
    "--package"
    "engineroom-rune"
  ];

  nativeBuildInputs = [
    pkg-config
    cmake
    copyDesktopItems
  ];
  dontUseCmakeConfigure = true;

  # rune-paint and rune-text read shaders and fonts from `../rune`, but vendoring
  # adds the version to each directory. Without a Cargo.toml, Cargo skips this one.
  postPatch = ''
    mkdir "$cargoDepsCopy/rune"
    ln -s "$cargoDepsCopy"/rune-[0-9]*/{src,assets} "$cargoDepsCopy/rune/"
  '';

  # nixpkgs asks these crates for system libraries. Build the sources pinned in
  # Cargo.lock instead, as the other installers do.
  preBuild = ''
    unset AWS_LC_SYS_USE_SYSTEM LIBSQLITE3_SYS_USE_PKG_CONFIG ZSTD_SYS_USE_PKG_CONFIG
  '';

  buildInputs = [ alsa-lib ] ++ runtimeLibraries;

  # The full suite runs in the repository CI.
  doCheck = false;

  desktopItems = [
    (makeDesktopItem {
      name = "engineroom";
      desktopName = "EngineRoom";
      comment = "Revise partidas de xadrez localmente com Stockfish";
      exec = "engineroom";
      icon = "engineroom";
      # The app id the window sets.
      startupWMClass = "engineroom-rune";
      categories = [
        "Game"
        "BoardGame"
      ];
    })
  ];

  # The app looks for `stockfish` beside its real executable. Keeping both in
  # libexec avoids clashing with another Stockfish in the user's profile.
  postInstall = ''
    mkdir -p "$out/libexec/engineroom"
    mv "$out/bin/engineroom-rune" "$out/libexec/engineroom/engineroom"
    ln -s "$out/libexec/engineroom/engineroom" "$out/bin/engineroom"
    ln -s ${lib.getExe' stockfish "stockfish"} "$out/libexec/engineroom/stockfish"

    install -Dm644 docs/brand/engineroom-icon.svg \
      "$out/share/icons/hicolor/scalable/apps/engineroom.svg"
    install -Dm644 -t "$out/share/licenses/engineroom" \
      LICENSE RUNE-LICENSE.txt THIRD_PARTY_NOTICES.md \
      assets/IBMPlex-LICENSE.txt assets/OCTICONS-LICENSE.txt
  '';

  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath runtimeLibraries} \
      "$out/libexec/engineroom/engineroom"
  '';

  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    "$out/bin/engineroom" --verify-update-version "$version"
    test -x "$out/libexec/engineroom/stockfish"
    runHook postInstallCheck
  '';

  meta = {
    description = "Local chess game review and play with Stockfish 19";
    homepage = "https://github.com/PedrFelip/EngineRoom";
    license = lib.licenses.gpl3Plus;
    mainProgram = "engineroom";
    platforms = [ "x86_64-linux" ];
  };
}
