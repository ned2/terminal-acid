# terminal-acid

A trippy music visualiser for the terminal. Build your own visuals live from a
rack of modular parts, or let it surprise you.

## Requirements

- Linux with PulseAudio, or PipeWire with its PulseAudio support, and the
  `libpulse` libraries
- A GPU with a Vulkan driver
- Rust 1.95 or later
- A terminal with 24-bit colour

In terminals that support Kitty graphics, such as Ghostty and Kitty, the picture
is sharp and runs at up to 60 fps. Elsewhere, and inside tmux, it is drawn with
half blocks at up to 30 fps.

## Usage

```
cargo run --release              # listen to what the computer is playing
cargo run --release -- --mic     # listen to the microphone
```

It opens with whatever you had last time. To start with something else, use
`--patch` with the name of a patch or a list of components, such as
`--patch cube,kaleidoscope,trails`. `--help` lists the other options.

| Key | |
|---|---|
| `?` | show or hide the list of keys |
| `e` | open or close the controls |
| `m` | switch between microphone and system audio |
| `+` `-` | sensitivity |
| `F11` | full screen: only the picture, until `F11` or `esc` |
| `q` | quit |

## The rack

The rack is a stack of components. **Sources** draw something, such as a cube or
a starfield. **Operators** change the picture so far, such as a kaleidoscope or
zoom trails. Most sliders can follow the music: the bass, mid, treble or beat, how
hard each beat hits, the drops, or a slow wave.

| Key | |
|---|---|
| `shift` with an arrow, or `tab` | select another component |
| `space` | bring the selected component in or out |
| `g` | surprise me: a random patch |
| `v` | vary the current patch a little |
| `A` | auto mode: let it surprise you or vary by itself, or switch that off |
| `k` | lock a component, so that `g` and `v` leave it alone |
| `u` `U` | undo, redo |
| `0` | reset a slider |
| `r` | reset every slider of the selected component |
| `c` | choose what a slider follows |
| `,` `.` | how strongly it follows |
| `s` `l` | save or load a patch |
| `b` | look through the gallery |

A new patch fades in over the old one, or the sliders glide if nothing else is
different. **Patch fade**, under Global in the sidebar, sets how many seconds that
takes; at 0 it changes at once. The old patch plays on while it fades, even if you
change again before it has gone.

It starts in auto mode, where the music picks the moment for the next surprise: a
drop, or a beat that hits hard enough. The longer it has been, the less hard that
has to be. **Auto pace** sets how soon it settles for less, or keeps it to drops
only. Press `A` to have it vary the patch instead, or to switch it off. These
changes hit at once, with only a short ghost of the old patch. Set **Patch fade** to
0 for a clean cut.

A drop is when the bass has been away for a few seconds and comes back with a bang.
In the status line, `drop ○` means that one may be coming, and `drop ●` that it has
just come.

Press `?` for the rest. Settings and patches are kept in
`~/.config/terminal-acid/`.

## The gallery

The program can look for patches by itself:

```
cargo run --release -- --sweep        # search for 10 minutes; --sweep=30 for 30
cargo run --release -- --gallery      # look through what it found
```

A sweep invents patches, throws out the duds, and fills a gallery with the 48
that look least alike. In the gallery, `←` `→` go through them, `s` keeps one as
a patch, `x` throws it away and `o` opens it in the rack. The next sweep replaces
some of what is left, and uses the patches you saved as parents for new ones.

## Adding your own

Components are WGSL shaders in `src/shaders/components/`. Edits show up as soon as
you save, and a new file is picked up while the program runs.
`src/shaders/common.wgsl` explains how a component works, and `twist.wgsl` is a
short example.

Any component can draw the symbols of the Glyphs source with `glyph()`. They come
from the [Noto fonts](https://fonts.google.com/noto), and `tools/glyphs.py` picks
which ones.

## Licence

[MIT](LICENSE)
