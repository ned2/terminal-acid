//! The list of keys, shown over the left of the picture.

type Group = (&'static str, &'static [(&'static str, &'static str)]);

const GROUPS: [Group; 7] = [
    (
        "Select (controls open)",
        &[
            ("shift ↑↓←→", "component, or trigger"),
            ("tab", "next one that plays"),
        ],
    ),
    (
        "Components (controls open)",
        &[
            ("space", "switch on or off"),
            ("a", "add another"),
            ("delete", "remove"),
            ("[ ]", "draw earlier or later"),
            ("k", "lock: g and m skip it"),
        ],
    ),
    (
        "Sliders (controls open)",
        &[
            ("↑ ↓", "choose a slider"),
            ("← →", "change it; ctrl: faster"),
            ("c C", "follow a clock, or none"),
            ("v V", "follow a signal, or none"),
            (", . < >", "follow less or more"),
            ("0 D", "to your default; set it"),
            ("r R", "the same for all of them"),
        ],
    ),
    (
        "Ideas",
        &[
            ("g", "surprise me"),
            ("m", "mutate it a little"),
            ("x z", "no, unpleasant: go back"),
            ("A", "auto mode on or off"),
            ("u U", "undo, redo"),
        ],
    ),
    (
        "Patches",
        &[
            ("s", "save this one"),
            ("l", "load one"),
            ("b", "look through the gallery"),
        ],
    ),
    (
        "Sound",
        &[("i", "microphone or computer"), ("+ -", "sensitivity")],
    ),
    (
        "Screen",
        &[
            ("e t", "controls, timeline views"),
            ("?", "this list"),
            ("F11", "only the picture"),
            ("q", "quit"),
        ],
    ),
];
/// How many of the groups go on the left when there are two columns.
const LEFT: usize = 3;

const COLUMN: usize = 38;
/// Where the keys and what they do start in a column.
const KEY: usize = 2;
const WHAT: usize = 13;

const HEADING: &str = "\x1b[1;38;5;80m";
const BRIGHT: &str = "\x1b[1;38;5;231m";
const PLAIN: &str = "\x1b[38;5;253m";

/// Some text in one style.
#[derive(Clone, PartialEq, Debug)]
pub struct Span {
    pub row: usize,
    pub column: usize,
    pub style: &'static str,
    pub text: &'static str,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Panel {
    pub width: u16,
    pub spans: Vec<Span>,
}

/// The rows that some groups take, with or without blank ones between them.
fn height(groups: &[Group], gap: usize) -> usize {
    groups.iter().map(|g| g.1.len() + 1 + gap).sum::<usize>() - gap
}

/// Lays the list out in one column, or in two if it is too tall for that. The
/// answer also says whether everything fits.
pub fn layout(rows: u16, cols: u16) -> (Panel, bool) {
    let (rows, cols) = (rows as usize, cols as usize);
    let (left, right) = GROUPS.split_at(LEFT);
    let two = height(left, 1).max(height(right, 1));
    let (columns, gap): (&[&[Group]], usize) = if height(&GROUPS, 1) <= rows {
        (&[&GROUPS], 1)
    } else if two <= rows && 2 * COLUMN <= cols {
        (&[left, right], 1)
    } else {
        (&[&GROUPS], 0)
    };
    let mut spans = Vec::new();
    for (i, groups) in columns.iter().enumerate() {
        // Off the top edge, if there is space.
        let tallest = columns.iter().map(|c| height(c, gap)).max().unwrap_or(0);
        let mut row = usize::from(tallest < rows);
        let mut add = |row, at, style, text| {
            spans.push(Span {
                row,
                column: i * COLUMN + at,
                style,
                text,
            });
        };
        for (heading, keys) in *groups {
            add(row, KEY, HEADING, *heading);
            for (key, what) in *keys {
                row += 1;
                add(row, KEY, BRIGHT, *key);
                add(row, WHAT, PLAIN, *what);
            }
            row += 1 + gap;
        }
    }
    let width = columns.len() * COLUMN;
    let inside = |s: &Span| s.row < rows && s.column + s.text.chars().count() <= cols;
    let fits = width <= cols && spans.iter().all(inside);
    spans.retain(inside);
    let width = width.min(cols) as u16;
    (Panel { width, spans }, fits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_fits_in_an_ordinary_window() {
        for (rows, cols, columns) in [(60, 40, 1), (42, 100, 1), (23, 80, 2), (35, 40, 1)] {
            let (panel, fits) = layout(rows, cols);
            assert!(fits, "{rows} by {cols}");
            assert_eq!(panel.width as usize, columns * COLUMN);
            for (i, a) in panel.spans.iter().enumerate() {
                let end = a.column + a.text.chars().count();
                assert!(end < panel.width as usize, "{a:?}");
                // Nothing runs into what is beside it.
                let clash = |b: &Span| b.row == a.row && (a.column..=end).contains(&b.column);
                assert!(!panel.spans[i + 1..].iter().any(clash), "{a:?}");
            }
        }
    }

    #[test]
    fn small_windows_do_no_harm() {
        for (rows, cols) in [(1, 1), (5, 20), (20, 60), (10, 200)] {
            let (panel, fits) = layout(rows, cols);
            assert!(!fits && panel.width <= cols);
            assert!(panel.spans.iter().all(|s| s.row < rows as usize));
        }
    }
}
