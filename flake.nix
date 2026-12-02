{
  description = "Kitty font-zoom watcher and focused Hyprland CLI";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/c5688f72f465acd2dc53167e410f19fd599a9533";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forEachSystem =
        function:
        nixpkgs.lib.genAttrs systems (
          system:
          function {
            inherit system;
            pkgs = import nixpkgs { inherit system; };
          }
        );
    in
    {
      packages = forEachSystem (
        { pkgs, ... }:
        let
          kitty-font-zoom = pkgs.callPackage ./package.nix { };
        in
        {
          inherit kitty-font-zoom;
          default = kitty-font-zoom;
        }
      );

      checks = forEachSystem (
        { pkgs, system }:
        {
          rust-build = self.packages.${system}.default;

          python-watcher =
            pkgs.runCommand "kitty-font-zoom-python-tests"
              {
                nativeBuildInputs = [ pkgs.python3 ];
              }
              ''
                mkdir -p tests
                cp ${./font_zoom.py} font_zoom.py
                cp ${./tests/test_font_zoom.py} tests/test_font_zoom.py
                python3 -m unittest discover -s tests -p 'test_font_zoom.py' -v
                touch $out
              '';

          cli =
            pkgs.runCommand "kitty-font-zoom-cli-tests"
              {
                nativeBuildInputs = [ pkgs.python3 ];
                KITTY_FONT_ZOOM_BIN = "${self.packages.${system}.default}/bin/kitty-font-zoom";
              }
              ''
                mkdir -p tests
                cp ${./tests/test_cli.py} tests/test_cli.py
                python3 -m unittest discover -s tests -p 'test_cli.py' -v
                touch $out
              '';
        }
      );

      devShells = forEachSystem (
        { pkgs, ... }:
        {
          default = pkgs.mkShell {
            packages = [
              pkgs.cargo
              pkgs.rustc
              pkgs.rustfmt
              pkgs.python3
            ];
          };
        }
      );

      formatter = forEachSystem ({ pkgs, ... }: pkgs.nixfmt);
    };
}
