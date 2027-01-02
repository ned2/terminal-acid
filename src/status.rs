//! The line at the bottom. What matters most stays when there is little room.

use crate::audio::{Analyser, Levels};
use crate::marks::Notes;

const BETWEEN: &str = " | ";

/// A part of the line.
struct Piece {
    /// Lower ones matter more.
    rank: u8,
    text: String,
    /// The room to keep for it, if its length changes, so that the others don't
    /// come and go.
    room: usize,
}

fn piece(rank: u8, room: usize, text: String) -> Piece {
    Piece { rank, text, room }
}

/// What is heard, and what comes of it, and for a moment what you have just done.
/// `room` is how many columns there are.
pub fn line(
    source: &str,
    levels: &Levels,
    analyser: &Analyser,
    fps: f32,
    auto: &str,
    news: Option<&str>,
    room: usize,
) -> String {
    let heard = match levels.primed {
        _ if levels.drop > 0.2 => '●',
        true => '○',
        false => '·',
    };
    let meters = format!(
        "bass {} mid {} treble {}",
        meter(levels.bass),
        meter(levels.mid),
        meter(levels.treble)
    );
    let beat = if levels.beat > 0.4 { '●' } else { '·' };
    let bpm = match levels.bpm {
        Some(bpm) => format!("{bpm:3.0} bpm"),
        None => "  – bpm".into(),
    };
    let mut pieces = vec![
        piece(7, 0, source.into()),
        piece(8, 0, meters),
        piece(3, 0, format!("beat {beat} drop {heard}")),
        piece(5, 0, bpm),
        piece(9, 0, format!("gain {:.2}", analyser.gain)),
        piece(10, 7, format!("{fps:.0} fps")),
        piece(6, 11, auto.into()),
    ];
    if let Some(notes) = &analyser.beats.notes {
        let new = match &analyser.beats.drops {
            new if new.since < 0.5 => '●',
            new if new.primed => '○',
            _ => '·',
        };
        let rank = if notes.error().is_some() { 1 } else { 4 };
        pieces.push(piece(rank, 0, marks(notes)));
        pieces.push(piece(2, 0, format!("new drop {new}")));
    }
    if let Some(news) = news {
        pieces.push(piece(0, 0, news.into()));
    }
    fit(pieces, room)
}

/// The gallery's own line, after the marks if you are making any.
pub fn gallery(line: String, notes: Option<&Notes>) -> String {
    match notes {
        Some(notes) => format!(" {}{BETWEEN}{}", marks(notes), line.trim_start()),
        None => line,
    }
}

fn marks(notes: &Notes) -> String {
    match notes.error() {
        Some(e) => format!("can't write the marks: {e}"),
        None => format!("d marks: {}", notes.marks()),
    }
}

/// Puts as many of them in a row as there is room for. The one that matters most
/// is always there.
fn fit(pieces: Vec<Piece>, room: usize) -> String {
    let mut order: Vec<&Piece> = pieces.iter().collect();
    order.sort_by_key(|p| p.rank);
    let (mut used, mut shown) = (1, Vec::new());
    for p in order {
        let between = if shown.is_empty() { 0 } else { BETWEEN.len() };
        let more = between + p.text.chars().count().max(p.room);
        if shown.is_empty() || used + more <= room {
            used += more;
            shown.push(p.rank);
        }
    }
    let shown = pieces.iter().filter(|p| shown.contains(&p.rank));
    let texts: Vec<&str> = shown.map(|p| p.text.as_str()).collect();
    format!(" {}", texts.join(BETWEEN))
}

/// A one-character level meter; the middle is the recent average.
fn meter(level: f32) -> char {
    [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][((level * 4.0) as usize).min(8)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is left of this many columns beside the buttons of the terminal.
    fn status_room(cols: usize) -> usize {
        cols - 39
    }

    #[test]
    fn what_matters_most_stays() {
        let mut a = Analyser::new();
        let levels = Levels {
            bpm: Some(128.0),
            ..Levels::default()
        };
        let show = |a: &Analyser, cols, auto| {
            let room = status_room(cols);
            let line = line("system audio", &levels, a, 60.0, auto, None, room);
            assert!(line.chars().count() <= room, "{cols}: {line}");
            line
        };
        let has = |line: &str, all: &[&str]| all.iter().all(|t| line.contains(t));
        assert!(has(
            &show(&a, 80, "auto on"),
            &["beat · drop ·", "128 bpm", "auto on"]
        ));
        assert!(has(
            &show(&a, 165, "auto on"),
            &["system audio", "bass", "gain 1.00", "60 fps"]
        ));
        // Nothing else comes or goes with a longer word.
        for cols in 60..165 {
            let other = show(&a, cols, "auto paused").replace("auto paused", "auto on");
            assert_eq!(show(&a, cols, "auto on"), other);
        }

        // The drops are what it's about while marking them.
        let path =
            std::env::temp_dir().join(format!("terminal-acid-status-{}", std::process::id()));
        a.beats.notes = Some(Notes::open(path.to_str().unwrap()).unwrap());
        let marking = ["beat · drop ·", "d marks: 0", "new drop ·"];
        for cols in [80, 120, 165] {
            assert!(has(&show(&a, cols, "auto on"), &marking), "{cols}");
        }
        assert!(show(&a, 120, "auto on").contains("128 bpm"));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn what_you_have_just_done_is_always_there() {
        let (a, levels) = (Analyser::new(), Levels::default());
        for cols in [80, 120, 151] {
            let room = status_room(cols);
            let news = Some("unpleasant; u takes it back");
            let line = line("demo", &levels, &a, 60.0, "auto on", news, room);
            assert!(line.ends_with("takes it back") && line.chars().count() <= room);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn failing_to_write_comes_first() {
        let mut a = Analyser::new();
        let mut notes = Notes::open("/dev/full").unwrap();
        notes.mark();
        a.beats.notes = Some(notes);
        for cols in [80, 120, 165] {
            let line = line(
                "demo",
                &Levels::default(),
                &a,
                60.0,
                "auto on",
                None,
                status_room(cols),
            );
            let seen: String = line.chars().take(status_room(cols)).collect();
            assert!(seen.contains("can't write the marks"), "{cols}: {line}");
        }
        let line = gallery(" 1/3 | look".into(), a.beats.notes.as_ref());
        assert!(line.starts_with(" can't write the marks") && line.ends_with(" | 1/3 | look"));
        assert_eq!(gallery(" 1/3 | look".into(), None), " 1/3 | look");
    }
}
