# terminal-acid

A trippy music visualiser for the terminal, with a modular rack for building
your own visuals live.

## Requirements

- Linux with PulseAudio, or PipeWire with its PulseAudio support, and the
  `libpulse` libraries
- A GPU with a Vulkan driver
- A recent Rust toolchain
- A terminal with 24-bit colour

In terminals that support Kitty graphics, such as Ghostty and Kitty, the picture
is sharp and runs at up to 60 fps. Elsewhere, and inside tmux, it is drawn with
half blocks at up to 30 fps.

## Usage

```
cargo run --release                    # listen to what the computer is playing
cargo run --release -- --mic           # listen to the microphone
cargo run --release -- --mic --rack    # start in the rack
```

`--help` lists the other options.

| Key | |
|---|---|
| `n` `p` `1`-`9` | change effect |
| `a` | change effect automatically |
| `r` | switch between the effects and the rack |
| `e` | open or close the controls |
| `m` | switch between microphone and system audio |
| `+` `-` | sensitivity |
| `h` | hide the status line |
| `q` | quit |

## The rack

The rack is a stack of components. **Sources** draw something, such as a cube or
a starfield. **Operators** change the picture so far, such as a kaleidoscope or
zoom trails. Most sliders can follow the music: the bass, mid, treble or beat, or
a slow wave.

| Key | |
|---|---|
| `1`-`9` `space` | bring components in and out |
| `g` | surprise me: a random patch |
| `v` | vary the current patch a little |
| `k` | lock a component, so that `g` and `v` leave it alone |
| `u` `U` | undo, redo |
| `c` | choose what a slider follows |
| `,` `.` | how strongly it follows |
| `s` `l` | save or load a patch |

The rest are shown in the sidebar. Settings and patches are kept in
`~/.config/terminal-acid/`.

## Adding your own

Effects and components are WGSL shaders in `src/shaders/`. Edits show up as soon
as you save, and a new file in `effects/` or `components/` is picked up while the
program runs. `component.wgsl` explains how a component works, and
`components/twist.wgsl` is a short example.

## Licence

[MIT](LICENSE)
