//! Puts frames on the terminal, as Kitty graphics or as half blocks.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture};
use crossterm::{cursor, execute, terminal};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;

use terminal_acid_core::help::Panel;
use terminal_acid_core::input::KeyCode;
use terminal_acid_core::settings::{Graphics, Name, Settings};
use terminal_acid_core::view::Room;

/// The best that this terminal can show.
pub fn detect() -> Graphics {
    suited(|name| std::env::var(name).unwrap_or_default().to_lowercase())
}

fn suited(var: impl Fn(&str) -> String) -> Graphics {
    // The pictures are files, which a terminal on another computer can't read.
    let remote = !var("SSH_CONNECTION").is_empty() || !var("SSH_TTY").is_empty();
    // tmux keeps the outer terminal's variables but blocks its graphics.
    let multiplexed = !var("TMUX").is_empty() || !var("STY").is_empty();
    let known = ["kitty", "ghostty", "wezterm"];
    let supported = known
        .iter()
        .any(|k| var("TERM").contains(k) || var("TERM_PROGRAM").contains(k));
    if supported && !multiplexed && !remote {
        Graphics::Kitty
    } else {
        Graphics::Blocks
    }
}

/// Clickable, at the right end of the status line.
const BUTTONS: &str = "e rack | o settings | F11 full | ? help ";

/// How much of the picture shows through the help, and the grey over the rest.
const THROUGH: f32 = 0.25;
const GREY: f32 = 28.0;
/// Frames the terminal may have waiting before we drop new ones.
const MAX_PENDING: usize = 2;
/// How long it may take the terminal to read the first one.
const PATIENCE: Duration = Duration::from_secs(1);

pub struct Screen {
    graphics: Graphics,
    /// Longest side of a Kitty frame. The terminal scales it up to fit.
    longest_side: f32,
    /// Frames a second with Kitty graphics, and with blocks.
    fps: [f32; 2],
    pub cols: u16,
    pub rows: u16,
    /// Columns taken by the sidebar on the right; 0 when it is closed.
    sidebar: u16,
    /// Whether the last row is kept for the status line.
    status_row: bool,
    /// The help that is on the screen now.
    help: Option<Panel>,
    clear: bool,
    frame: u64,
    /// Files sent to the terminal, which deletes each one once it is read.
    pending: VecDeque<PathBuf>,
    /// When the first was sent, until the terminal has read one.
    unread: Option<Instant>,
    /// What went wrong in other threads, to print when the screen closes.
    trouble: Arc<Mutex<Vec<String>>>,
}

impl Screen {
    pub fn open(graphics: Graphics, config: &Settings) -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        // From here on, dropping this puts the terminal back, even on an error.
        let mut screen = Self {
            graphics,
            longest_side: config[Name::LongestSide].value,
            fps: fps(config),
            cols: 0,
            rows: 0,
            sidebar: 0,
            status_row: true,
            help: None,
            clear: false,
            frame: 0,
            pending: VecDeque::new(),
            unread: None,
            trouble: Arc::default(),
        };
        execute!(
            io::stdout(),
            terminal::EnterAlternateScreen,
            cursor::Hide,
            EnableMouseCapture
        )?;
        // Leave the alternate screen first, or a panic message is lost with it.
        let default_hook = std::panic::take_hook();
        let (main, trouble) = (thread::current().id(), screen.trouble.clone());
        std::panic::set_hook(Box::new(move |info| {
            // The picture goes on without any other thread.
            if thread::current().id() != main {
                if let Ok(mut trouble) = trouble.lock() {
                    trouble.push(info.to_string());
                }
                return;
            }
            restore();
            default_hook(info);
        }));
        (screen.cols, screen.rows) = terminal::size()?;
        Ok(screen)
    }

    pub fn resized(&mut self) -> io::Result<()> {
        (self.cols, self.rows) = terminal::size()?;
        self.clear = true;
        Ok(())
    }

    /// Goes along with the settings. Returns whether this changed the size of the
    /// picture.
    pub fn set_up(&mut self, config: &Settings) -> bool {
        self.fps = fps(config);
        let longest_side = config[Name::LongestSide].value;
        let changed = self.longest_side != longest_side;
        self.longest_side = longest_side;
        changed
    }

    /// Returns whether this changed the size of the picture.
    pub fn set_sidebar(&mut self, width: u16) -> bool {
        let changed = width != self.sidebar;
        self.clear |= changed;
        self.sidebar = width;
        changed
    }

    /// Returns whether this changed the size of the picture.
    pub fn set_status_row(&mut self, on: bool) -> bool {
        let changed = on != self.status_row;
        self.clear |= changed;
        self.status_row = on;
        changed
    }

    pub fn room(&self) -> Room {
        Room {
            cols: self.cols,
            rows: self.picture_rows(),
            kitty: self.graphics == Graphics::Kitty,
        }
    }

    pub fn picture_cols(&self) -> u16 {
        self.cols.saturating_sub(self.sidebar).max(1)
    }

    /// The key for the button here, if there is one.
    pub fn button(&self, column: u16, row: u16) -> Option<KeyCode> {
        if !self.status_row || row + 1 != self.rows {
            return None;
        }
        button_at((column + buttons(self.cols).len() as u16).checked_sub(self.cols)?)
    }

    /// Rows for the picture: all but the status line.
    pub fn picture_rows(&self) -> u16 {
        self.rows.saturating_sub(self.status_row as u16).max(1)
    }

    /// The best render size for this terminal.
    pub fn picture_size(&self) -> (u32, u32) {
        let (cols, rows) = (self.picture_cols() as u32, self.picture_rows() as u32);
        if self.graphics == Graphics::Blocks {
            return (cols, rows * 2);
        }
        let (cell_w, cell_h) = match terminal::window_size() {
            Ok(w) if w.width > 0 && w.height > 0 => (
                w.width as f32 / w.columns as f32,
                w.height as f32 / w.rows as f32,
            ),
            _ => (8.0, 16.0),
        };
        let (w, h) = (cols as f32 * cell_w, rows as f32 * cell_h);
        let scale = (self.longest_side / w.max(h)).min(1.0);
        (((w * scale) as u32).max(1), ((h * scale) as u32).max(1))
    }

    /// Time from one frame to the next.
    pub fn interval(&self) -> Duration {
        let fps = match self.graphics {
            Graphics::Kitty => self.fps[0],
            Graphics::Blocks => self.fps[1],
        };
        Duration::from_secs_f64(1.0 / f64::from(fps))
    }

    /// Goes over to blocks if the terminal never reads the pictures. Returns whether
    /// this changed the size of the picture.
    pub fn check_graphics(&mut self) -> bool {
        self.tidy();
        if self.unread.is_none_or(|since| since.elapsed() < PATIENCE) {
            return false;
        }
        self.unread = None;
        self.graphics = Graphics::Blocks;
        for path in self.pending.drain(..) {
            let _ = fs::remove_file(path);
        }
        self.clear = true;
        true
    }

    /// Forgets the pictures that the terminal has read.
    fn tidy(&mut self) {
        let before = self.pending.len();
        self.pending.retain(|p| p.exists());
        if self.pending.len() < before {
            self.unread = None;
        }
    }

    /// Shows a frame. Returns false if the terminal is behind and it was dropped.
    pub fn show(
        &mut self,
        pixels: &mut [u8],
        width: u32,
        height: u32,
        sidebar: &[String],
        help: Option<&Panel>,
        status: Option<&str>,
    ) -> io::Result<bool> {
        if self.help.as_ref() != help {
            self.help = help.cloned();
            self.clear = true; // or old letters would stay behind the picture
        }
        if let Some(help) = help {
            let part = help.width as f32 / self.picture_cols() as f32;
            dim(
                pixels,
                width as usize,
                (width as f32 * part).round() as usize,
            );
        }
        let mut out = Vec::new();
        // Synchronized update: the terminal applies it all at once.
        out.extend(b"\x1b[?2026h\x1b[H");
        if self.clear {
            out.extend(b"\x1b[0m\x1b[2J");
        }
        match self.graphics {
            Graphics::Kitty => {
                self.tidy();
                if self.pending.len() >= MAX_PENDING {
                    return Ok(false);
                }
                self.kitty(&mut out, pixels, width, height)?;
                if let Some(help) = help {
                    letters(&mut out, help);
                }
            }
            Graphics::Blocks => blocks(&mut out, pixels, width as usize, help),
        }
        for (i, line) in sidebar.iter().enumerate() {
            write!(out, "\x1b[{};{}H{line}", i + 1, self.picture_cols() + 1)?;
        }
        if self.status_row {
            write!(out, "\x1b[{};1H\x1b[0m\x1b[K", self.rows)?;
        }
        if let Some(status) = status.filter(|_| self.status_row) {
            write!(out, "\x1b[2m{}\x1b[0m", status_line(status, self.cols))?;
        }
        out.extend(b"\x1b[?2026l");
        let mut stdout = io::stdout().lock();
        stdout.write_all(&out)?;
        stdout.flush()?;
        self.clear = false;
        Ok(true)
    }

    fn kitty(
        &mut self,
        out: &mut Vec<u8>,
        pixels: &[u8],
        width: u32,
        height: u32,
    ) -> io::Result<()> {
        self.frame += 1;
        // The protocol only lets terminals delete files with this name part.
        let path = PathBuf::from(format!(
            "/dev/shm/tty-graphics-protocol-terminal-acid-{}-{}",
            std::process::id(),
            self.frame
        ));
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?
            .write_all(pixels)?;
        // Two image ids take turns, so the old frame stays until the new one is up.
        let (id, old) = (1 + self.frame % 2, 1 + (self.frame + 1) % 2);
        // Behind the letters of the help, which have no background of their own.
        let z = if self.help.is_some() { -1 } else { 0 };
        write!(
            out,
            "\x1b_Ga=T,q=2,f=32,t=t,s={width},v={height},i={id},c={},r={},z={z},C=1;{}\x1b\\\x1b_Ga=d,d=I,i={old},q=2\x1b\\",
            self.picture_cols(),
            self.picture_rows(),
            base64(path.to_str().unwrap().as_bytes()),
        )?;
        if self.frame == 1 {
            self.unread = Some(Instant::now());
        }
        self.pending.push_back(path);
        Ok(())
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        if self.graphics == Graphics::Kitty {
            // The terminal may be gone already, and `print!` would panic.
            let _ = write!(io::stdout(), "\x1b_Ga=d,d=A,q=2\x1b\\");
        }
        restore();
        for path in &self.pending {
            let _ = fs::remove_file(path);
        }
        for trouble in self.trouble.lock().iter().flat_map(|t| t.iter()) {
            let _ = writeln!(io::stderr(), "{trouble}");
        }
    }
}

/// Frames a second with Kitty graphics, and with blocks.
fn fps(config: &Settings) -> [f32; 2] {
    [Name::FpsKitty, Name::FpsBlocks].map(|n| config[n].value)
}

pub enum Wait {
    Input,
    Nothing,
    /// The terminal has gone away.
    Closed,
}

/// Waits for a key, the mouse or a resize. Unlike `event::poll`, it notices when
/// the terminal is closed; crossterm 0.29 would then loop for ever.
pub fn wait(timeout: Duration) -> io::Result<Wait> {
    let stdin = io::stdin();
    if !stdin.is_terminal() {
        return Ok(if event::poll(timeout)? {
            Wait::Input
        } else {
            Wait::Nothing
        });
    }
    let mut fds = [PollFd::new(&stdin, PollFlags::IN)];
    let time = Timespec {
        tv_sec: timeout.as_secs() as _,
        tv_nsec: timeout.subsec_nanos() as _,
    };
    match poll(&mut fds, Some(&time)) {
        // A signal, such as the one for a resize, which crossterm looks into.
        Ok(_) | Err(Errno::INTR) => {}
        Err(e) => return Err(e.into()),
    }
    if fds[0].revents().intersects(PollFlags::HUP | PollFlags::ERR) {
        return Ok(Wait::Closed);
    }
    Ok(if event::poll(Duration::ZERO)? {
        Wait::Input
    } else {
        Wait::Nothing
    })
}

fn restore() {
    let _ = execute!(
        io::stdout(),
        DisableMouseCapture,
        cursor::Show,
        terminal::LeaveAlternateScreen
    );
    let _ = terminal::disable_raw_mode();
}

/// The key for whatever is this far into `BUTTONS`.
/// The buttons, if there is room for them.
fn buttons(cols: u16) -> &'static str {
    if cols as usize >= BUTTONS.len() {
        BUTTONS
    } else {
        ""
    }
}

/// How many characters of the status can be seen.
pub fn status_room(cols: u16) -> usize {
    (cols as usize).saturating_sub(buttons(cols).len() + 1)
}

/// The status and the buttons, exactly as wide as the terminal.
fn status_line(status: &str, cols: u16) -> String {
    let status: String = status.chars().take(status_room(cols)).collect();
    let buttons = buttons(cols);
    let room = cols as usize - buttons.len();
    format!("{status:<room$}{buttons}")
}

fn button_at(x: u16) -> Option<KeyCode> {
    let mut end = 0;
    let button = BUTTONS.split('|').find(|b| {
        end += b.len() + 1;
        (x as usize) < end
    })?;
    match button.split_whitespace().next()? {
        "F11" => Some(KeyCode::F(11)),
        key => key.chars().next().map(KeyCode::Char),
    }
}

/// Darkens the left of the picture, so that letters can be read over it.
fn dim(pixels: &mut [u8], width: usize, part: usize) {
    for row in pixels.chunks_exact_mut(width * 4) {
        for pixel in row[..part.min(width) * 4].as_chunks_mut::<4>().0 {
            for c in &mut pixel[..3] {
                *c = (*c as f32 * THROUGH + GREY * (1.0 - THROUGH)) as u8;
            }
        }
    }
}

/// Writes the help over a picture that is behind the text.
fn letters(out: &mut Vec<u8>, help: &Panel) {
    for span in &help.spans {
        let (row, column) = (span.row + 1, span.column + 1);
        let _ = write!(
            out,
            "\x1b[{row};{column}H\x1b[0m{}{}",
            span.style, span.text
        );
    }
    out.extend(b"\x1b[0m");
}

/// Draws two pixels in each character, or a letter of the help on their average.
/// Adding the letters afterwards would make them flicker in tmux.
fn blocks(out: &mut Vec<u8>, pixels: &[u8], width: usize, help: Option<&Panel>) {
    let mut letters = HashMap::new();
    for span in help.iter().flat_map(|h| &h.spans) {
        let places = (span.column..).map(|x| (span.row, x));
        letters.extend(places.zip(span.text.chars().map(|c| (c, span.style))));
    }
    for (y, rows) in pixels.chunks_exact(width * 4 * 2).enumerate() {
        if y > 0 {
            out.extend(b"\r\n");
        }
        let (top, bottom) = rows.split_at(width * 4);
        let mut last = None;
        let pairs = top.as_chunks::<4>().0.iter().zip(bottom.as_chunks::<4>().0);
        for (x, (t, b)) in pairs.enumerate() {
            if let Some((letter, style)) = letters.get(&(y, x)) {
                let [r, g, b] = [0, 1, 2].map(|i| t[i].midpoint(b[i]));
                let _ = write!(out, "{style}\x1b[48;2;{r};{g};{b}m{letter}\x1b[0m");
                last = None;
                continue;
            }
            // Only send colours when they change: far less for tmux to parse.
            if last != Some((t, b)) {
                let _ = write!(
                    out,
                    "\x1b[38;2;{};{};{};48;2;{};{};{}m",
                    t[0], t[1], t[2], b[0], b[1], b[2]
                );
                last = Some((t, b));
            }
            out.extend("▀".as_bytes());
        }
        out.extend(b"\x1b[0m");
    }
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in bytes.chunks(3) {
        let n = u32::from_be_bytes([0, c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)]);
        for i in 0..4 {
            if i <= c.len() {
                s.push(ABC[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphics_suit_the_terminal() {
        let found = |set: &[(&str, &str)]| {
            suited(|name| {
                let found = set.iter().find(|(n, _)| *n == name);
                found.map_or(String::new(), |(_, value)| value.to_string())
            })
        };
        let ghostty = ("TERM", "xterm-ghostty");
        assert_eq!(found(&[ghostty]), Graphics::Kitty);
        assert_eq!(found(&[("TERM_PROGRAM", "wezterm")]), Graphics::Kitty);
        assert_eq!(found(&[("TERM", "xterm-256color")]), Graphics::Blocks);
        for other in ["TMUX", "STY", "SSH_CONNECTION", "SSH_TTY"] {
            assert_eq!(found(&[ghostty, (other, "x")]), Graphics::Blocks);
        }
    }

    #[test]
    fn pictures_that_nobody_reads_give_way_to_blocks() {
        let ago = Instant::now().checked_sub(PATIENCE * 2);
        for read in [true, false] {
            let path = std::env::temp_dir().join(format!("terminal-acid-{}", std::process::id()));
            let mut screen = Screen {
                graphics: Graphics::Kitty,
                longest_side: 1280.0,
                fps: [60.0, 30.0],
                cols: 80,
                rows: 24,
                sidebar: 0,
                status_row: true,
                help: None,
                clear: false,
                frame: 1,
                pending: VecDeque::from([path.clone()]),
                unread: Some(Instant::now()),
                trouble: Arc::default(),
            };
            fs::write(&path, "").unwrap();
            assert!(!screen.check_graphics()); // not yet
            if read {
                fs::remove_file(&path).unwrap();
            }
            assert!(!screen.check_graphics());
            screen.unread = screen.unread.and(ago);
            assert_eq!(screen.check_graphics(), !read);
            assert_eq!(screen.graphics == Graphics::Blocks, !read);
            assert!(!path.exists() && !screen.check_graphics());
            std::mem::forget(screen); // or it would put the terminal back
        }
    }

    #[test]
    fn help_shows_the_picture_through() {
        let mut pixels = [255; 4 * 2 * 4]; // four wide, one row of characters
        dim(&mut pixels, 4, 2);
        assert_eq!(pixels[4..8], [84, 84, 84, 255]);
        assert_eq!(pixels[8..12], [255; 4]);
        let help = terminal_acid_core::help::Panel {
            width: 2,
            spans: vec![terminal_acid_core::help::Span {
                row: 0,
                column: 1,
                style: "",
                text: "?",
            }],
        };
        let mut out = Vec::new();
        blocks(&mut out, &pixels, 4, Some(&help));
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("▀\x1b[48;2;84;84;84m?\x1b[0m\x1b[38"));
    }

    #[test]
    fn the_status_line_always_fits() {
        for cols in [0, 1, 20, 39, 40, 41, 80, 200] {
            let line = status_line(&" demo | 120 bpm".repeat(20), cols);
            assert_eq!(line.chars().count(), cols as usize);
            assert_eq!(line.contains("help"), cols >= 40);
        }
    }

    #[test]
    fn buttons_are_where_they_are_drawn() {
        let at = |text| button_at(BUTTONS.find(text).unwrap() as u16);
        for text in ["e rack", "rack"] {
            assert_eq!(at(text), Some(KeyCode::Char('e')));
        }
        for text in ["o settings", "settings"] {
            assert_eq!(at(text), Some(KeyCode::Char('o')));
        }
        for text in ["F11", "full"] {
            assert_eq!(at(text), Some(KeyCode::F(11)));
        }
        for text in ["? help", "help"] {
            assert_eq!(at(text), Some(KeyCode::Char('?')));
        }
    }

    #[test]
    fn base64_matches_rfc_4648() {
        for (raw, want) in [
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(raw.as_bytes()), want);
        }
    }
}
