# Same release asset as scripts/fetch-stockfish.mjs: the universal binary picks
# the best instruction set at run time, unlike the baseline build in nixpkgs.
{
  lib,
  stdenv,
  fetchurl,
  autoPatchelfHook,
}:

stdenv.mkDerivation {
  pname = "stockfish-universal";
  version = "19";

  src = fetchurl {
    url = "https://github.com/official-stockfish/Stockfish/releases/download/sf_19/stockfish-linux-x86-64-universal.tar.gz";
    sha256 = "9defc0d4e55d49c65a6d042f3e571a39fcea499ade6dbe741b53b8c65e03611f";
  };

  nativeBuildInputs = [ autoPatchelfHook ];
  buildInputs = [ stdenv.cc.cc.lib ];

  dontStrip = true;

  installPhase = ''
    runHook preInstall
    install -Dm755 stockfish-linux-x86-64-universal "$out/bin/stockfish"
    install -Dm644 Copying.txt "$out/share/licenses/stockfish/Copying.txt"
    runHook postInstall
  '';

  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    printf 'uci\nquit\n' | "$out/bin/stockfish" | grep -x 'id name Stockfish 19'
    runHook postInstallCheck
  '';

  meta = {
    description = "Official Stockfish 19 universal binary";
    homepage = "https://stockfishchess.org";
    license = lib.licenses.gpl3Plus;
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
    platforms = [ "x86_64-linux" ];
  };
}
