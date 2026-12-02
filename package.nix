{
  lib,
  rustPlatform,
}:

rustPlatform.buildRustPackage {
  pname = "kitty-font-zoom";
  version = (lib.importTOML ./Cargo.toml).package.version;

  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./Cargo.toml
      ./Cargo.lock
      ./src
    ];
  };

  cargoLock.lockFile = ./Cargo.lock;
  doCheck = true;

  meta = {
    description = "Control kitty font zoom in the focused Hyprland window";
    license = lib.licenses.mit;
    mainProgram = "kitty-font-zoom";
    platforms = lib.platforms.linux;
  };
}
