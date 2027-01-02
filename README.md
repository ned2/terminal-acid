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
is sharp and runs at up to 60 fps. Elsewhere, and inside tmux or over SSH, it is
drawn with half blocks at up to 30 fps.

## Usage

```
cargo run --release              # listen to what the computer is playing
cargo run --release -- --mic     # listen to the microphone
```

It always opens with the same rack. To start with something else, use `--patch` with
the name of a patch or a list of components, such as
`--patch cube,kaleidoscope,trails`. `--help` lists the other options.

Nothing else carries over by itself either: how you have set the sliders and the settings
is gone when you quit, unless you [save it](#your-own-defaults).

What you had last time is in the list of patches (`l`) as `(last session)`, in case you
didn't save it.

| Key | |
|---|---|
| `?` | show or hide the list of keys |
| `e` | open or close the rack |
| `o` | open or close the [settings](#the-settings) |
| `esc` | close what is open, one thing at a time |
| `t` | the timeline: the waveform, then the spectrogram, then off (needs Kitty graphics) |
| `i` | switch between microphone and system audio |
| `+` `-` | sensitivity |
| `F11` | full screen: only the picture, until `F11` or `esc` |
| `q` | quit |

## The rack

The rack is a stack of components. **Sources** draw something, such as a cube or
a starfield. **Operators** change the picture so far, such as a kaleidoscope or
zoom trails. The city is a source with an open sky: the sources before it show up
behind its towers. Most sliders can follow something heard in the music, such as the
bass, and a clock that goes on steadily, such as a slow wave, or both at once.

| Key | |
|---|---|
| `shift` with an arrow | select another component (`alt` works too) |
| `tab` | go to the next component that is playing |
| `↑` `↓` | choose a slider |
| `←` `→` | change it; faster with `ctrl` |
| `[` `]` | draw the selected component earlier or later |
| `space` | bring the selected component in or out |
| `h` | hide the selected component, if you never want it |
| `g` | surprise me: a random patch |
| `m` | mutate the current patch a little |
| `x` | no: go back to the one before, and remember that you didn't like this |
| `z` | the same for one that is unpleasant to look at |
| `A` | auto mode: let the music change the patch, or not |
| `k` | lock a component, so that `g` and `m` leave it alone |
| `u` `U` | undo, redo |
| `0` | put a slider at your default, and pressed again, as it ships |
| `r` | put every slider of the selected component at your defaults |
| `D` `R` | make how the slider is set your default, or all of the component's |
| `c` `v` | choose a clock (`c`) or a signal (`v`) for a slider to follow |
| `C` `V` | stop following the clock or the signal |
| `<` `>` | follow the clock less or more; below zero it pushes the other way |
| `,` `.` | the same for the signal |
| `s` `l` | save or load a patch |
| `b` | look through the gallery |

If a slider follows only a clock or only a signal, the keys for either work on it. In
the sidebar, the dot is where you have set a slider, and the line from there shows what
pushes it right now: violet for the clock and orange for the signal. A thin orange line
is what the signal takes back from the clock. With the mouse, click in the two columns
to change what a slider follows, scroll for how strongly, and right click to stop it.

The list of patches stays open while you try them, and shows what is playing in each.
`esc` closes it.

A new patch fades in over the old one, or the sliders glide if nothing else is
different. **Patch fade**, in the settings, is how many seconds that
takes; at 0 it changes at once. The old patch plays on while it fades, even if you
change again before it has gone.

## The settings

Everything that isn't part of a patch is in a sidebar of its own, in the same place as the
rack: how loud the sound is taken to be, how patches change, what the triggers do, how
sharp the picture is and how fast the clocks go. What you change counts at once. The line
at the bottom says what the selected setting does.

| Key | |
|---|---|
| `↑` `↓` | choose a setting |
| `tab` | go to the next group |
| `←` `→` | change it; faster with `ctrl` |
| `space` | switch it on or off; anywhere in a trigger's group, the trigger |
| `enter` | open the page for the components or the clocks; `esc` goes back |
| `0` `D` | to your default, or make this your default |
| `r` `R` | the same for the whole group |

The keys for playing, such as `g`, `m` and `u`, work here too.

**Components** is where you choose which ones are in the rack, and in what order they are
listed. What you hide isn't picked by surprises, mutations and sweeps either. Patches that
you saved with it still play as they were.

| Key | |
|---|---|
| arrows, `tab` | choose a component |
| `space` | show or hide it |
| `[` `]` | move it up or down the list |
| `r` | go back to the lists that ship; it asks first |

These changes, and `h` in the rack, are kept at once.

The microphone is never switched on by accident: only `i`, a click on `mic`, or `enter`
when it asks does that. To have it on at every start, `D` wants a second press.

## The music

Two things listen to the music:

- **Signals** move sliders. A signal is a number from 0 to 1: how much bass, mid or
  treble there is, a jump on every `beat`, `hit` (like `beat`, but only as high as the
  beat was hard), or a `drop`. What follows what is part of the patch.
- **Triggers** change the patch, in auto mode. They are the same for every patch.

How you set the triggers doesn't change the signals, with one exception: **Break**
decides what counts as a drop for both. So it also changes when the `drop` signal
jumps and when components react to a drop, even with the trigger or auto mode off.

**Clocks** move sliders as well, but steadily. `pulse` swells on each beat of the tempo,
and `bar` once in four beats, though it can't tell which of them is the first. `wave`
takes 8 seconds and `slow` 30, whatever is playing. You can change all but the first on
the **Clocks** page of the settings, which shows how each one moves. They are the same for
every patch.

The status bar shows the tempo. It takes a few seconds to find, and shows `–` if there
is no steady beat; then `pulse` and `bar` are still. It may count half or twice as fast
as you would.

| Trigger | Listens for | |
|---|---|---|
| **Drop** | the bass coming back with a bang | **Break**: how long it has to be away first. A complete stop counts sooner. |
| **Hit** | one of the hardest beats lately | for music where some beats stand out; if they are all alike, it waits |
| **Beat** | any beat | for when nothing else has happened for a while |

**Does** is what the trigger does to the patch:

- **surprise**: a new patch, but for what is locked
- **mutate**: a few small changes of any kind
- **swap**: brings one component in, or takes one out
- **tweak**: moves some sliders or changes what they follow, with the same components
- **preset**: one of the patches you saved, but for what is locked. Each has its turn
  before any comes again.

**Rest** is how many seconds must have passed since the last change. When you change
something yourself, they all wait five seconds. Select a trigger in the settings to see
what it is waiting for, and switch it on or off with `space`.

Auto mode is on at the start; `A` switches it off. These changes hit at once, with
only a short ghost of the old patch. Set **Patch fade** to 0 for a clean cut. It goes on
while the settings are open, so you can see what the triggers do.

In the status line, `drop ○` means that a drop may be coming, and `drop ●` that it
has just come. `auto hit!` shows which trigger has just changed the patch.

**The timeline** (`t`) shows the sound of the last minute over the top of the picture, with
now at the right edge. Each trigger has its own symbol, which is also in front of its
name in the settings: `▼` Drop, `▲` Hit and `■` Beat.

- A large symbol with a line below it is where the trigger changed the patch.
- A small one at the bottom is a drop or a hard beat that was heard, but changed nothing:
  the trigger was resting or off, for instance. For ordinary beats there is none, as
  there are two a second.

Press `t` again for the spectrogram, which shows the same time by pitch: bass at the
bottom, high notes at the top, and brighter where it is louder. It helps to see why Drop
did or didn't fire. Drop goes by the bass, which is below the small pink marks at both
edges: look for it going dark, for how long, and whether it comes back all at once. A third
`t` closes the timeline.

There is a faint line every ten seconds. The timeline needs Kitty graphics, so it isn't
there inside tmux or over SSH. **Timeline**, in the settings, is how many seconds it shows.

Press `?` for the rest.

## Your own defaults

`D` makes how the selected slider is set, and what it follows, your default. From then on
it starts like that, and surprises begin there too. This works in the settings as
well. A `•` after a name means that your default isn't the one that
ships. To go back to that one, press `0` twice and then `D`.

Your files are in `~/.config/terminal-acid/`, and you can edit them too. They only say
what is different from what ships, and edits show up as soon as you save. What you have
moved in the meantime stays where it is.

`components/cube.toml` is about the sliders of the Cube:

```toml
[sliders]
size = 0.3
speed = { value = 1, range = [0, 2], follows = { bass = 0.5 } }
```

A plain number is the value. `follows` is how much a signal or a clock adds at its
highest, and `range` is how far you, surprises and mutations can go. There are also `step`
and `label`. Patches that you have saved don't change, even if they go outside your range.

`settings.toml` is for everything that isn't part of a patch:

```toml
change.patch_fade = 5

[triggers.beat]
does = "swap"
rest = 20

[start]
patch = "slow cube"
sidebar = "rack"

[rack]
sources = ["cube", "orb", "starfield"]
```

Under `[rack]`, `sources` and `operators` list what is in the rack. Your list takes the place
of the one that ships, so components that are added later stay hidden until you show them.

All the settings are in
[`crates/core/src/settings.toml`](crates/core/src/settings.toml). The sliders of each
component are in `crates/core/src/shaders/components/`. What is under `[start]` and
`full_screen` only count at the start, and so does an `input` of `"mic"`.

A mistake in a file only costs the entry that it is in. The program says where it is, and
the settings show it until the file is right.

## Patches

Patches are in `patches/`, in the same folder. They are TOML files as well:

```toml
[[component]]
name = "cube"
on = true

[component.sliders]
amount = 1
size = { value = 0.7, follows = { wave = 0.57, beat = 0.38 }, within = [0.1, 2] }
```

`follows` is how much a signal adds at its highest, and `within` is where that stops.
The components are in the order that they are drawn in. Those that are out are only
there if you have tuned them, for when you bring them in.

Patches and settings from older versions are converted at the first start. The old files are then in
`before-toml/`, in the same folder.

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

Press `z` instead of `x` for one that is unpleasant to look at, such as when it jumps
about so much that it makes you queasy.

`x` and `z` also work while you play, where they go back to the last patch that you
said nothing against, and saving a new patch counts as a yes. `u` takes an answer back.

Your answers are remembered in `answers/`, next to your patches, even if you delete
the patch later. Sweeps skip anything that looks almost the same as
something you have judged.

## Adding your own

A component is two files in `crates/core/src/shaders/components/`: a WGSL shader, such as
`twist.wgsl`, and `twist.toml` with its title, its kind and its sliders. Edits to either
show up as soon as you save, and new ones are picked up while the program runs.
`crates/core/src/shaders/common.wgsl` explains how a component works, and Twist is a short example.

A new component is hidden at first. Show it on the Components page of the settings, or for
everyone by adding it to a list under `[rack]` in `crates/core/src/settings.toml`. `layer` in
its `.toml` says where it is usually drawn: those with a higher one go over the others.

The settings that aren't part of a patch, such as how the triggers begin, are in
`crates/core/src/settings.toml`. To change one only for yourself, see
[Your own defaults](#your-own-defaults).

Any component can draw the symbols of the Glyphs source with `glyph()`. They come
from the [Noto fonts](https://fonts.google.com/noto), and `tools/glyphs.py` picks
which ones.

## Licence

[MIT](LICENSE)
