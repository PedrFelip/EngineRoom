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

  buildInputs = [ alsa-lib ] ++ runtimeLibraries;

  # The full suite runs in the repository CI.
  doCheck = false;

  desktopItems = [
    (makeDesktopItem {
      # Matches the app id set by the window.
      name = "engineroom-rune";
      desktopName = "EngineRoom";
      comment = "Revise partidas de xadrez localmente com Stockfish";
      exec = "engineroom-rune";
      icon = "engineroom-rune";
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
    mv "$out/bin/engineroom-rune" "$out/libexec/engineroom/"
    ln -s "$out/libexec/engineroom/engineroom-rune" "$out/bin/engineroom-rune"
    ln -s ${lib.getExe' stockfish "stockfish"} "$out/libexec/engineroom/stockfish"

    install -Dm644 docs/brand/engineroom-icon.svg \
      "$out/share/icons/hicolor/scalable/apps/engineroom-rune.svg"
    install -Dm644 -t "$out/share/licenses/engineroom" \
      LICENSE RUNE-LICENSE.txt THIRD_PARTY_NOTICES.md \
      assets/IBMPlex-LICENSE.txt assets/OCTICONS-LICENSE.txt
  '';

  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath runtimeLibraries} \
      "$out/libexec/engineroom/engineroom-rune"
  '';

  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    "$out/bin/engineroom-rune" --verify-update-version "$version"
    test -x "$out/libexec/engineroom/stockfish"
    runHook postInstallCheck
  '';

  meta = {
    description = "Local chess game review and play with Stockfish 19";
    homepage = "https://github.com/PedrFelip/EngineRoom";
    license = lib.licenses.gpl3Plus;
    mainProgram = "engineroom-rune";
    platforms = [ "x86_64-linux" ];
  };
}
