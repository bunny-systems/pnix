{
  lib,
  stdenv,
  rustPlatform,
  installShellFiles,
  makeWrapper,
  curl,
  gitMinimal,
  patch,
}:
let
  cargo = lib.importTOML ./Cargo.toml;
in
rustPlatform.buildRustPackage {
  pname = "pnix";
  inherit (cargo.package) version;

  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./Cargo.lock
      ./Cargo.toml
      ./nix
      ./src
    ];
  };

  cargoLock = {
    lockFile = ./Cargo.lock;
    outputHashes."climax-0.0.1" = "sha256-jvzMW4eKZYBv5EbXUesdYaU1fQktPhLT8lAYCwajz1E=";
  };

  nativeBuildInputs = [
    installShellFiles
    makeWrapper
  ];

  # Nix itself has to be the one that is installed, because it talks to the running daemon.
  postInstall = ''
    wrapProgram $out/bin/pnix --prefix PATH : ${
      lib.makeBinPath [
        curl
        gitMinimal
        patch
      ]
    }
  ''
  + lib.optionalString (stdenv.buildPlatform.canExecute stdenv.hostPlatform) ''
    for shell in bash fish nu zsh; do
      COMPLETE=$shell $out/bin/pnix > pnix.$shell
    done
    installShellCompletion pnix.{bash,fish,nu,zsh}

    CARESS_MAN=man CARESS_MAN_DATE="$(date --utc --date=@$SOURCE_DATE_EPOCH +'%B %-d, %Y')" $out/bin/pnix
    installManPage man/*
  '';

  # The tests need a Nix store, which the sandbox does not have.
  doCheck = false;

  meta = {
    inherit (cargo.package) description;
    homepage = "https://github.com/bunny-systems/pnix";
    license = lib.licenses.eupl12;
    mainProgram = "pnix";
  };
}
