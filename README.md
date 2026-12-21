# blueplayer

A small Rust overlay for Bluetooth playback on Wayland. It displays the `Title`
sent by the phone through BlueZ. Enable Bluetooth lyrics in your music app for
line-by-line lyrics. If the app only sends a song title, that's what you'll see.

## Install

Requires Rust, pkg-config, GTK4 and gtk4-layer-shell development files, BlueZ,
and a Wayland compositor that supports layer-shell.

```sh
cargo install --locked --git https://github.com/Shyliuli/blueplayer
blueplayer
```

Run `blueplayer` again to close it. Hover over the lyric for previous,
play/pause and next. Pausing keeps the controls visible. Drag the overlay
to move it. The panel shows track info, progress, and phone battery when
available. Repeat and shuffle show the modes reported by the phone. Some
players expose the settings but do not confirm remote changes.

`[历史]` shows the six most recent tracks observed while blueplayer was running,
not the phone's queue. History and position are saved in
`$XDG_DATA_HOME/blueplayer` (normally `~/.local/share/blueplayer`).

## SwayFX

Make sure `blueplayer` is on Sway's `PATH`. Add this to your SwayFX config
and reload. On plain Sway use only the first line; blur is a compositor effect.

```sway
bindsym --no-repeat Control+Shift+B exec blueplayer
blur enable
layer_effects "blueplayer" {
    blur enable;
}
```
