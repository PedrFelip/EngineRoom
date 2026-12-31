{
  lib,
  stdenv,
  fetchurl,
  appimageTools,
  autoPatchelfHook,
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
  # Updated by the Release workflow after each publication.
  release = lib.importJSON ./release.json;
  inherit (release) version;
  pname = "engineroom";
in
stdenv.mkDerivation {
  inherit pname version;

  # The published AppImage already holds the app and Stockfish. Extracting it
  # avoids compiling anything and running through an FHS sandbox.
  src = appimageTools.extract {
    inherit pname version;
    src = fetchurl {
      url = "https://github.com/PedrFelip/EngineRoom/releases/download/v${version}/engineroom-rune_${version}_x86_64.AppImage";
      inherit (release) sha256;
    };
  };

  nativeBuildInputs = [
    autoPatchelfHook
    copyDesktopItems
  ];

  buildInputs = [
    alsa-lib
    stdenv.cc.cc.lib
  ];

  # winit, wgpu and fontconfig open these with dlopen, so the executable does
  # not list them.
  runtimeDependencies = map lib.getLib [
    fontconfig
    libxkbcommon
    vulkan-loader
    wayland
    libx11
    libxcb
    libxcursor
    libxi
    libxrandr
  ];

  dontConfigure = true;
  dontBuild = true;
  dontStrip = true;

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
  installPhase = ''
    runHook preInstall

    install -Dm755 usr/bin/engineroom-rune "$out/libexec/engineroom/engineroom"
    install -Dm755 usr/bin/stockfish "$out/libexec/engineroom/stockfish"
    mkdir -p "$out/bin"
    ln -s "$out/libexec/engineroom/engineroom" "$out/bin/engineroom"

    install -Dm644 usr/share/icons/hicolor/256x256/apps/engineroom-rune.png \
      "$out/share/icons/hicolor/256x256/apps/engineroom.png"
    install -Dm644 -t "$out/share/licenses/engineroom" \
      usr/lib/engineroom-rune/*LICENSE* usr/lib/engineroom-rune/THIRD_PARTY_NOTICES.md

    runHook postInstall
  '';

  doInstallCheck = true;
  # autoPatchelf runs in postFixup, before this phase.
  installCheckPhase = ''
    runHook preInstallCheck
    "$out/bin/engineroom" --verify-update-version "$version"
    printf 'uci\nquit\n' | "$out/libexec/engineroom/stockfish" | grep '^id name Stockfish'
    runHook postInstallCheck
  '';

  meta = {
    description = "Local chess game review and play with Stockfish";
    homepage = "https://github.com/PedrFelip/EngineRoom";
    license = lib.licenses.gpl3Plus;
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
    mainProgram = "engineroom";
    platforms = [ "x86_64-linux" ];
  };
}
