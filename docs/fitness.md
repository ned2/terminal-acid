# What could stand in for your judgement in an unattended sweep

Analysis and recommendation, 31 December 2026. Nothing described here is built yet.

Each claim is marked by where it comes from:

- **[M]** measured here, with the sample size
- **[L]** from literature or documentation; "abstract" means I could not see the full text
- **[O]** my opinion

"The rater" means Claude (Opus 5.6) looking at contact sheets. **No rating in this report is yours.** That is the largest gap, and step 2 of the build order closes it.

## Recommendation

Don't look for one number that means "good". Use four layers, each doing only what it is reliable at:

1. **Hard gates** throw out what is broken: dark, washed out, flashing, static, or not following the music.
2. **A cheap picture score** guides the search. It is a small model fitted to ratings, computed from rendered frames.
3. **An archive of different looks** (MAP-Elites) replaces the usual population. The best patch of each *kind* survives, so a sweep returns a gallery and not 24 copies of one winner.
4. **A Claude model as judge** looks at contact sheets of the archive only, a few times per sweep. Then you look at the gallery.

Replace the ratings behind layer 2 with yours as soon as there are about 40 to 100 comparisons from you.

Why this shape: I ran five small sweeps, and only the version with gates, score and archive gave results that were both better than random and varied.

| What the sweep maximised [M] | Patches tried | Result |
|---|---|---|
| Motion + reaction to sound | 504 | Black and white strobe. 24 of 24 flash more than 3 times a second |
| Colour + contrast + detail | 624 | One oversaturated picture, 24 times. None pass the gates |
| Fitted score, no gates | 432 | Attractive, but one look, and 24 of 24 flash too fast |
| Fitted score + gates | 624 | Safe, but still one look (6 sets of components in 24) |
| **Fitted score + gates + archive** | 1,464 | 57 patches with 42 different sets of components; 55 pass the gates |

![Winners of the first four sweeps](fitness/gaming.jpg)

*Three winners each: A motion, B colour, C fitted score, D with gates. Columns are moments in the same test song; the last is silence.*

![Ten patches from the archive](fitness/archive.jpg)

*Ten patches from the archive. Rows 1 and 4 are near twins, so the archive also needs a check for duplicates.*

In a blind mix of 48 patches, the archive's patches beat fresh random ones that had passed today's filter [M]:

| Rated by | 16 from the archive | 16 random | Chance that an archive patch beats a random one |
|---|---|---|---|
| Me | 7.1 | 5.2 | 85% |
| A fresh Claude that knew nothing of the experiment | 6.9 | 4.6 | 82% |

(One-sided p = 0.0003 and 0.001. The random patches had the better operator order suggested below; the archive's did not. Both raters are the same model that supplied the ratings behind the score, so this shows that the machinery works, not that you will like the result.)

Within the archive, the score hardly predicted the ratings (rank correlation 0.30 and 0.03, n = 16). So it can steer a sweep, but it can't pick the winner. That is what layer 4 and you are for.

## Two things to fix now, sweep or not

### 1. The default operator order

Order should stay out of the genetic search, as you decided. But *which* fixed order you use matters a lot.

Across 26 patches, changing the operator order altered the predicted rating far less (standard deviation 0.24) than changing the patch did (0.94). Trying 5 other orders gained about as much as 5 ordinary variations (0.43 against 0.45, the first on only 7 patches). So order adds nothing special to a search. [M]

Three pairs of operators are different. I compared both orders side by side, with the labels hidden [M]:

| Pair | Preferred | Times |
|---|---|---|
| tile, kaleidoscope | **tile first** (one large figure instead of wallpaper) | 12 of 12 |
| glitch, twist | **glitch first** (the tears bend with the swirl) | 8 of 8 |
| trails, edges | trails first (the other way often washes out) | 6 of 8, could be chance |

`in_order` in `crates/core/src/rack.rs` leaves the operators in the order of `BUILT_IN`, which puts kaleidoscope before tile and twist before glitch: the losing order in both clear cases. I suggest **tile, glitch, kaleidoscope, twist, trails, colour, edges, polar**. Only the three pairs were tested; the rest of that order is a guess. The labels were hidden, but I had formed the idea from earlier sheets and the difference is easy to recognise, so confirm it with your own eye.

![Operator order](fitness/order.jpg)

*Four patches, suggested order above, the other below: tile/kaleidoscope twice, glitch/twist, trails/edges.*

### 2. The flashing check

The current check counts jumps in the *average* brightness of the whole picture, so it misses large areas that flash while others go dark. WCAG 2.2 sets the limit at three flashes in any second, where a flash is a pair of opposing changes of 10% or more of maximum relative luminance, over a large enough area [L].

With my approximation of that rule, **7 to 16 of 88 patches that pass today's filter exceed the limit**; 6 did so at all three settings I tried [M]. The spread comes from picture size and frame rate, so the exact share is uncertain. My version is not a certified test and ignores the separate rule for red.

This matters more in a sweep than now: two of the five searches ran straight towards flashing.

## The candidates

Render times are from this machine (Ryzen 7 7730U, integrated graphics, 15 GB memory).

| Candidate | What it really measures | How a search games it | Cost per patch | Verdict |
|---|---|---|---|---|
| Genome only | Which components are on | Settles on one favoured combination | almost nothing | Use for diversity, not quality |
| Today's `judge` | Obvious failures in 1.2 s | Sits just inside each limit | 39 ms | Keep as first gate |
| Still-picture measures | Colour, contrast, clutter, symmetry | Oversaturation, clutter | about 0.1 s to render 11 s at 128 × 72, plus measuring | Input to the score, never alone |
| Reaction to sound (song against silence) | Whether sound changes the picture | Strobing | one more render | Gate |
| Sync with the beat | Whether motion follows onsets | Pulsing everything on each kick | same renders | Gate, and shown to you |
| Fitted score | The rater's average taste | Drifts to one look | same renders | Guides the search |
| Claude on contact sheets | A typical, consistent taste | Pretty stills; misses jitter | $0.0001 to $0.003 a look, by model | Judge the archive only |
| Local aesthetic model | Appeal of photos and AI images | Photo-like gloss | not measured | Skip |
| Embeddings (CLIP, SigLIP) | Similarity of pictures | Noise counts as novel | not measured | Later, for duplicates |
| Novelty alone | Difference from what was seen | Finds new kinds of rubbish | cheap | Only inside the archive |
| Your choices in use | Your taste, with noise | Can't be gamed, but is sparse | free | Start logging now |

### 1. Genome only

- Which components are on, how many, and the number of links predicted the ratings with a cross-validated rank correlation of 0.38, against 0.59 for rendered measures; combining them gave 0.58 (n = 96) [M].
- The clearest single effect was tile: 4.75 on average with it, 6.26 without. Those patches used today's operator order, which may be part of the cause. The number of links had no visible effect.
- Rendering is cheap enough here that skipping it saves little.

### 2. Claude as judge

**How to show motion in stills.** One row per patch, nine frames: just before a kick, on it, 67 ms and 200 ms after, breakdown, build-up, drop, 1.3 s later, and silence. Eight patches fit in a 1660 × 842 sheet. The kick cells and the silence column make the reaction to music readable. Stills can't show jitter, smoothness or how tiring something gets.

**Consistency** [M]. 48 patches rated and 24 pairs judged twice, by fresh contexts, with new labels and a new order:

| | Opus 5.6 | Haiku 5.5 |
|---|---|---|
| Rank correlation between two runs | 0.90 (0.80 to 0.96) | 0.66 (0.47 to 0.82) |
| Same winner when the two sides were swapped | 22 of 24 | 22 of 24 |
| First item chosen, over both runs | 22 of 48 | 26 of 48 |

- I saw no position bias, but with 48 choices only a strong one would show. A study of 15 judge models found that the bias varies by judge and task, and is worst when the two candidates are close in quality [L: [Shi et al.](https://arxiv.org/abs/2406.07791)].
- An older benchmark found models closer to people in pairs than in scores (GPT-4V agreed with people about 79% and 70% of the time) [L: [Chen et al.](https://arxiv.org/abs/2402.04788)]. Here Opus was steady either way, while Haiku used a narrower range of scores and did better in pairs.
- Consistent does not mean right. In a study of abstract images, each person was consistent, but agreement between people was much lower than for real-world images [L, abstract: [Vessel & Rubin 2010](https://doi.org/10.1167/10.2.18)]. A later paper puts shared taste at about 20% for abstract images against 46% for real scenes [L, search excerpt only: [Chamberlain](https://research.gold.ac.uk/30836/1/Chamberlain_Aesthetics.pdf)].

**Recommended use:** Opus 5.6, scores from sheets, each patch seen twice in different shuffles and averaged. Use pairs only to separate the top few.

**How to call it.** `claude -p` with `--output-format json`, `--json-schema`, `--allowedTools "Read"` and the image paths in the prompt uses your normal login. The API is cheaper per call because it carries no agent instructions, and its Batch mode costs half but answers later. Max, Ultra and Team plans include monthly API credits that must be claimed; these don't cover Claude Code [L: [docs](https://platform.claude.com/docs/en/about-claude/api-credits-for-subscribers)]. Either way the pictures leave your machine.

### 3. Rendered measures

- Best single predictors of the ratings (n = 96): colourfulness 0.47, difference between moments 0.41, contrast 0.37, motion 0.37 [M]. Brightness works best in the middle of its range.
- About 30 measures were tried, so some of the weaker correlations will be chance.
- **Flashing correlated positively with the ratings (0.31).** Stills don't look unpleasant when they flash. That is why the fitted score drove straight into it, and why flashing must be a gate and never part of a score.
- **Sync works as a measurement but not as a quality score.** Against the right song it scored a median 0.38, against a wrong song 0.02, and right beat wrong for 39 of 40 patches. But it did not predict the ratings (0.09). Judges who see stills can hardly notice sync, so this says little about how much *you* would care.
- In a study with 34 people, visuals driven by the music were rated a better match than undriven ones (7.1 and 6.8 against 4.5 of 10), and the main complaint was a lack of visible connection. It used one song [L, excerpts read: [Graf et al.](https://arxiv.org/abs/2106.10134)].
- The renderer gives the same frames for the same input, so you can render one patch with song and with silence and know that the sound caused the difference.
- 64 × 36 is too small for some measures: colourfulness ranked patches quite differently from 320 × 180 (0.44), while 128 × 72 did better (0.79) and costs almost the same to render (0.37 ms against 0.30 ms a frame). Based on 16 patches.
- Today's verdict depends on its short clip: 7 of 96 verdicts changed with 11 s of another song, including 5 of the 8 rejections. "Deaf" never fired; the lowest value seen was 8.3 against a limit of 1.5.

### 4. Learned aesthetic models

- The LAION predictor is a small head on CLIP ViT-L/14, a 1.7 GB download, and would also need a Python or ONNX runtime. SigLIP 2 base is about 1.5 GB. I did not install or test either.
- An audit traces the LAION predictor's taste to photography contests, AI image fans and 18 volunteers [L, search excerpt: [Taylor et al.](https://arxiv.org/abs/2601.09896)]. That is far from this material.

### 5. What earlier projects found

- **Fixed measures give a house style.** Images evolved for one measure have a recognisable look, and some measures allow little variety [L, abstract: [den Heijer & Eiben 2010](https://doi.org/10.1007/978-3-642-12242-2_32)]. My runs show the same.
- **The best measure changes with the material.** One complexity measure correlated 0.87 with an artist's scores on one set of images, while a different one was best on another, at 0.57. The authors advise against using them as the only fitness [L: [McCormack et al.](https://arxiv.org/abs/2102.02332)].
- **Electric Sheep** used votes as fitness, and its author concluded that it amplified its human contributors more than it optimised [L, abstract: [Draves 2005](https://doi.org/10.1007/978-3-540-32003-6_46)].
- **Fixed targets mislead.** Images that people had found in Picbreeder in about 12 generations were often missed when set as a goal: 11 of 20 runs reached one, 1 of 20 another [L, excerpts read: [Woolley & Stanley 2011](https://groups.csail.mit.edu/EVO-DesignOpt/gecco2011Proceedings/proceedings/p957.pdf)].
- **MAP-Elites** keeps the best solution for each kind [L: [Mouret & Clune](https://arxiv.org/abs/1504.04909)]. Used with a language model as judge, for texts, it worked, but the match with people dropped at the very top scores [L: [Bradley et al.](https://arxiv.org/abs/2310.13032)]. Expect the same here.

### 6. Your choices while using the program

| Signal | Meaning [O] |
|---|---|
| Save | Strong yes |
| Loading a saved patch again | Strongest yes |
| Lock | Yes to that component, not to the whole patch |
| Undo within a few seconds | No |
| Vary | Mild yes: worth exploring |
| Time on screen | Weak. Count it only while sound plays and keys were pressed recently |

There are no saved patches yet, so there is nothing to learn from today. Log these locally from now on. They will be too few to drive a sweep for a long time, but they are good for checking the score.

## The fitness in detail

**Gates (all must hold).** The gated sweeps used these limits, at 96 × 54 and 30 fps. Treat them as starting points.

- At most 3 flashes in any second, measured over areas (I suggest counting at 60 fps, which I did not do in the sweeps)
- Lit share above 8%, and fewer than 10% of frames nearly black
- Nearly white below 10%, very bright below 35%
- Frame-to-frame change above 1 and not noise-like
- Clear difference between song and silence, and sync at least 0.1 above chance

**Score.** Ridge regression on the ranks of about 30 measures and their squares. Leave flashing out (my sweeps still had it in, held back only by the gate). Refit it when new ratings arrive.

**Archive.** I used clutter × symmetry × motion with 4 steps each (64 cells, 57 filled). Clutter and motion are strongly related (0.79), so I would change the axes to **clutter × symmetry × main source component** [O, untested]. Also refuse a patch that is nearly identical to one already kept.

**Breeding.** Choose parents evenly from the archive, not by score. 60% variation with the existing `vary`, 40% crossover that swaps whole components. Add a few new random patches each round. Sources come first and order is never varied.

The 96 rated patches came from the older stacks, in which a source could follow an operator (37 of 96 did). The sweeps themselves used sources first.

## Finding out whether it matches your taste

**One session of 40 pairs, about 10 to 15 minutes.** Two patches, full screen, with your own music; one key flips between them, another picks.

- 32 new pairs, and 8 of them shown again later with sides swapped. The repeats show how consistent you are, which is the most any proxy can reach.
- Choose pairs where the score and Claude *disagree*, plus some at random. Report agreement on the random ones separately.
- With 40 separate pairs, a proxy needs **26 right** to beat guessing (p = 0.04). If its true rate is 70%, that test succeeds 81% of the time; at 60%, only 32%. With 32 pairs it is a little weaker, so treat it as a first check.

| Result | Then |
|---|---|
| Claude agrees with you on 65% or more | Keep it as judge |
| Only the score does | Drop Claude |
| Neither does | Refit the score on your pairs, and collect about 100 before the next sweep |
| You contradict yourself on 3 or more of 8 repeats | The pairs were too similar; choose more different ones |

## Budget

**One sweep: archive of 64 to 72 cells, 100 rounds of 32 = 3,200 patches.**

| | Estimate | Based on |
|---|---|---|
| Time | 25 to 55 minutes | 0.43 to 1.0 s per patch measured with Python measuring and other work running [M]. Rust should be nearer the low end |
| Overnight version | 20,000 patches in 2.5 to 5.5 hours | same |
| Judging | 10 times × 64 patches × 2 views = 160 sheets | at most; unchanged patches can be skipped |
| Your time | 10 minutes with the gallery | |

It shares the graphics chip with your desktop, so run it at low priority with a pause between patches.

**Money for the judging** (documented prices; 1,860 image tokens a sheet, about 400 of instructions, and 600 of output, which is an assumption):

| Model | Live | Batch |
|---|---|---|
| Haiku 5.5 | $0.08 | $0.04 |
| Sonnet 5.6 | $1.70 | $0.85 |
| **Opus 5.6** | **$3.40** | **$1.70** |

If the model thinks for 2,000 tokens a sheet instead, Opus costs about $8 live. Judging every patch and not just the archive would cost about $17. In my tests a fresh Opus context read 12 sheets in about 14 s, so live judging adds only minutes. `claude -p` adds agent instructions to every call: my 12-sheet runs used 56,000 tokens in total, of which the pictures were less than half. Send many sheets per call.

Prices: [pricing](https://platform.claude.com/docs/en/about-claude/pricing), [image tokens](https://platform.claude.com/docs/en/build-with-claude/vision).

## What to build first

1. **Fix the operator order and the flashing check.** Both help `surprise` today.
2. **The pair test, and logging of save, undo, lock and load.** Everything later depends on it. Until then, all scores are Claude's taste.
3. **A headless sweep** with gates, score and archive, no Claude yet. Fixed test song with quiet and loud sections, plus one very different song.
4. **A gallery**: step through the archive full screen, keep or reject. Every choice is another rating.
5. **Claude as judge**, only if step 2 shows that it agrees with you.

## Signs that it isn't working

- **The decisive one:** hide random patches among the gallery (1 in 4). If you don't keep sweep patches clearly more often, stop and refit. In my test 82 to 85% of comparisons went to the sweep.
- The score climbs while Claude's ratings of the same patches stay flat: the search is exploiting the score.
- Fewer than about half of the archive's patches have their own set of components (I got 42 of 57).
- Many patches sit just inside a gate, especially at exactly 3 flashes a second.
- Patches do well on the test song and badly on your music.

## Limits of this work

- All ratings are Claude's, from stills. Nobody watched anything move.
- My ratings and the fresh Opus ratings agree (0.85 to 0.88), but we are the same model, so that is not independent support.
- One run per kind of sweep. The archive run had 2.3 to 3.4 times as many tries as the others, so its lead in variety is not a perfectly fair comparison.
- The test song is synthetic: 126 bpm, with groove, breakdown, build-up and drop.
- The half-block terminal look was not tested separately; 128 × 72 is close to it in detail.
- The experiments used a copy of the source taken before the change to two sections.
