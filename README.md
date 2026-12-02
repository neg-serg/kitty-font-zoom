# kitty-font-zoom

A standalone Kitty font-size watcher and its focused `kitty-font-zoom` command.
The watcher scales each Kitty OS window's font with its pixel area. The CLI adjusts
the focused Kitty window through Hyprland and Kitty's remote-control socket.

## Watcher

Copy `font_zoom.py` into Kitty's configuration directory (normally
`~/.config/kitty`) and enable it in `kitty.conf`:

```conf
watcher font_zoom.py
```

The initial settled window size and font size form an anchor. Later resizes use
`anchor_font * sqrt(area / anchor_area)`, rounded to quarter points. The result is
clamped to 6 points and twice the anchor font. Startup settling, a small deadzone,
and a self-change grace period prevent resize feedback loops.

A manual font change at an unchanged window size becomes the new anchor, so Kitty
zoom keys and wheel-driven changes survive later resizes. Resizing a split still
affects the whole Kitty OS window because font size is per OS window.

### Kitty keys

These mappings change only the current OS window:

```conf
map --allow-fallback=shifted,ascii kitty_mod+equal change_font_size current +0.5
map --allow-fallback=shifted,ascii kitty_mod+minus change_font_size current -0.5
map --allow-fallback=shifted,ascii kitty_mod+0     change_font_size current 0
```

To pause or resume following from Kitty, set the `font_zoom` user variable:

```sh
kitten @ set-user-vars font_zoom=off
kitten @ set-user-vars font_zoom=on
```

Pausing restores the configured font size and disables resize following for that
OS window. Resuming anchors the watcher at its current size and font size.

## Command and Hyprland mouse bindings

Build and install the command with `nix build`; it appears as
`result/bin/kitty-font-zoom`. It supports:

```text
kitty-font-zoom up       # Increase by 0.5 points
kitty-font-zoom down     # Decrease by 0.5 points
kitty-font-zoom reset    # Restore the configured size
kitty-font-zoom off      # Pause this OS window
kitty-font-zoom on       # Resume this OS window
kitty-font-zoom toggle   # Toggle pause state
```

The command obtains the focused window PID from `hyprctl activewindow -j` and uses
`unix:/tmp/kitty-$pid`. A failed probe, invalid PID, or missing socket is a silent
successful no-op. Thus non-Kitty focused windows need no special handling.

Kitty cannot map scroll events directly, so Hyprland can provide mouse zoom:

```conf
bind = SUPER CTRL, mouse_up, exec, kitty-font-zoom up
bind = SUPER CTRL, mouse_down, exec, kitty-font-zoom down
bind = SUPER CTRL, mouse:274, exec, kitty-font-zoom reset
bind = SUPER CTRL, Z, exec, kitty-font-zoom toggle
```

## Development

The Rust crate has no third-party dependencies. Watcher and CLI tests use only the
Python standard library, fake Kitty objects, fake `hyprctl`/`kitten` executables,
and a temporary Unix socket; no display or network is used.

```sh
python3 -m unittest discover -s tests -p 'test_font_zoom.py' -v
cargo test --offline
cargo build --offline
python3 -m unittest discover -s tests -p 'test_cli.py' -v
nix flake check -L
```

Enter `nix develop` for Rust and Python tools. Run `nix fmt` for Nix formatting and
`cargo fmt` for Rust formatting.

## License

MIT; see [LICENSE](LICENSE).
