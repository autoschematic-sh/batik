use std::{
    borrow::Cow,
    collections::HashMap,
    ffi::c_void,
    path::Path,
    sync::{
        Arc, LazyLock, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering},
    },
};

use alacritty_terminal::{
    Term,
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::{Dimensions, Scroll},
    index::{Column, Point, Side},
    selection::{Selection, SelectionType},
    sync::FairMutex,
    term::{Config, cell::Flags, color::Colors, point_to_viewport, viewport_to_point},
    tty::{self, Options, Shell},
    vte::{
        Params, Parser, Perform,
        ansi::{Color, CursorShape, NamedColor, Processor, Rgb},
    },
};
use anyhow::{Context, Result};
use std::fmt::Write as _;

static NEXT_ID: AtomicU32 = AtomicU32::new(1);
static SESSIONS: LazyLock<Mutex<HashMap<u32, Weak<Terminal>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const INITIAL_SIZE: WindowSize = WindowSize {
    num_cols: 80,
    num_lines: 24,
    cell_width: 8,
    cell_height: 17,
};

type WakeFn = extern "C" fn(*mut c_void);
type TextFn = extern "C" fn(*mut c_void, *const u8, usize);

#[derive(Clone)]
struct Listener(Arc<Events>);

struct Events {
    observer: Mutex<Option<(usize, WakeFn)>>,
    sender: OnceLock<EventLoopSender>,
    size: Mutex<WindowSize>,
    clipboard: Mutex<Option<String>>,
    exited: AtomicBool,
    status: AtomicI32,
}

impl Events {
    fn wake(&self) {
        // Detaching the view synchronizes with any notification in flight.
        if let Some((context, wake)) = *self.observer.lock().unwrap() {
            wake(context as *mut c_void);
        }
    }

    fn send(&self, message: Msg) {
        if let Some(sender) = self.sender.get() {
            let _ = sender.send(message);
        }
    }

    fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() && !self.exited.load(Ordering::Acquire) {
            self.send(Msg::Input(Cow::Owned(bytes)));
        }
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let events = &self.0;
        match event {
            Event::PtyWrite(text) => events.write(text.into_bytes()),
            Event::ColorRequest(index, reply) => {
                events.write(reply(default_color(index)).into_bytes())
            }
            Event::TextAreaSizeRequest(reply) => {
                let size = *events.size.lock().unwrap();
                events.write(reply(size).into_bytes());
            }
            Event::ClipboardStore(_, text) => {
                *events.clipboard.lock().unwrap() = Some(text);
                events.wake();
            }
            Event::ChildExit(code) => events.status.store(code, Ordering::Relaxed),
            Event::Exit => {
                events.exited.store(true, Ordering::Release);
                events.wake();
            }
            Event::Wakeup | Event::MouseCursorDirty | Event::CursorBlinkingChange => events.wake(),
            _ => {}
        }
    }
}

struct Terminal {
    term: Arc<FairMutex<Term<Listener>>>,
    events: Arc<Events>,
}

pub struct Session {
    id: u32,
    terminal: Arc<Terminal>,
}

impl Session {
    pub fn start(root: &Path, program: Option<(String, Vec<String>)>) -> Result<Self> {
        let mut env: HashMap<String, String> = [
            ("TERM".into(), "xterm-256color".into()),
            ("COLORTERM".into(), "truecolor".into()),
            ("TERM_PROGRAM".into(), "Batik".into()),
        ]
        .into_iter()
        .collect();
        if program.as_ref().is_some_and(|(name, _)| name == "nvim") {
            env.insert(
                "NVIM_LOG_FILE".into(),
                if cfg!(windows) { "NUL" } else { "/dev/null" }.into(),
            );
        }
        let options = Options {
            shell: program.map(|(program, args)| Shell::new(program, args)),
            working_directory: Some(root.to_owned()),
            drain_on_exit: true,
            env,
            #[cfg(windows)]
            escape_args: true,
        };
        let pty = tty::new(&options, INITIAL_SIZE, 0).context("Starting terminal process")?;
        let events = Arc::new(Events {
            observer: Mutex::new(None),
            sender: OnceLock::new(),
            size: Mutex::new(INITIAL_SIZE),
            clipboard: Mutex::new(None),
            exited: AtomicBool::new(false),
            status: AtomicI32::new(-1),
        });
        let listener = Listener(events.clone());
        let config = Config::default();
        let term = Arc::new(FairMutex::new(Term::new(
            config,
            &Size(INITIAL_SIZE),
            listener.clone(),
        )));
        let io = EventLoop::new(term.clone(), listener, pty, true, false)
            .context("Starting terminal I/O")?;
        let _ = events.sender.set(io.channel());
        io.spawn();
        Ok(Self::register(term, events))
    }

    fn register(term: Arc<FairMutex<Term<Listener>>>, events: Arc<Events>) -> Self {
        let terminal = Arc::new(Terminal { term, events });
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        SESSIONS
            .lock()
            .unwrap()
            .insert(id, Arc::downgrade(&terminal));
        Self { id, terminal }
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn exit_status(&self) -> Option<i32> {
        self.terminal
            .events
            .exited
            .load(Ordering::Acquire)
            .then(|| self.terminal.events.status.load(Ordering::Relaxed))
    }
}

#[derive(Default)]
pub struct Transcript {
    session: Option<Session>,
    parser: Parser,
    processor: Processor,
}

impl Transcript {
    pub fn id(&mut self) -> u32 {
        self.session
            .get_or_insert_with(|| {
                let events = Arc::new(Events {
                    observer: Mutex::new(None),
                    sender: OnceLock::new(),
                    size: Mutex::new(INITIAL_SIZE),
                    clipboard: Mutex::new(None),
                    exited: AtomicBool::new(false),
                    status: AtomicI32::new(-1),
                });
                let mut term = Term::new(
                    Config::default(),
                    &Size(INITIAL_SIZE),
                    Listener(events.clone()),
                );
                self.processor.advance(&mut term, b"\x1b[?25l");
                Session::register(Arc::new(FairMutex::new(term)), events)
            })
            .id()
    }

    pub fn clear(&mut self) {
        self.parser = Parser::default();
        self.processor = Processor::default();
        if let Some(session) = &self.session {
            let terminal = &session.terminal;
            self.processor.advance(
                &mut *terminal.term.lock(),
                b"\x1b[0m\x1b[2J\x1b[3J\x1b[H\x1b[?25l",
            );
            terminal.events.wake();
        }
    }

    pub fn append(&mut self, text: &str, color: Option<u8>) {
        self.id();
        let terminal = &self.session.as_ref().unwrap().terminal;
        let mut printable = LogText(String::new());
        if let Some(color) = color {
            let _ = write!(printable.0, "\x1b[{color}m");
            for character in text.chars() {
                match character {
                    '\n' => printable.execute(b'\n'),
                    '\t' => printable.execute(b'\t'),
                    character if !character.is_control() => printable.print(character),
                    _ => (),
                }
            }
            printable.0.push_str("\x1b[0m");
        } else {
            self.parser.advance(&mut printable, text.as_bytes());
        }
        self.processor
            .advance(&mut *terminal.term.lock(), printable.0.as_bytes());
        terminal.events.wake();
    }
}

// A transcript accepts colors and line formatting from a child process.
// It never interprets cursor movement, terminal queries or clipboard requests.
struct LogText(String);

impl Perform for LogText {
    fn print(&mut self, character: char) {
        self.0.push(character);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\n' => self.0.push_str("\r\n"),
            b'\r' | b'\t' => self.0.push(char::from(byte)),
            _ => (),
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediate: &[u8], ignored: bool, action: char) {
        if ignored || !intermediate.is_empty() || action != 'm' {
            return;
        }
        self.0.push_str("\x1b[");
        for (index, group) in params.iter().enumerate() {
            if index > 0 {
                self.0.push(';');
            }
            for (position, value) in group.iter().enumerate() {
                if position > 0 {
                    self.0.push(':');
                }
                let _ = write!(self.0, "{value}");
            }
        }
        self.0.push('m');
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        SESSIONS.lock().unwrap().remove(&self.id);
        self.terminal.events.send(Msg::Shutdown);
    }
}

struct Size(WindowSize);

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }
    fn screen_lines(&self) -> usize {
        self.0.num_lines.into()
    }
    fn columns(&self) -> usize {
        self.0.num_cols.into()
    }
}

const ANSI: [u32; 16] = [
    0x191c1e, 0xdd807c, 0x9fc392, 0xe2bb82, 0x8daee2, 0xc5a0d6, 0x89c5c2, 0xd1d8d4, 0x687472,
    0xf49992, 0xb9d2b4, 0xf0d0a2, 0xaac7f2, 0xddb5ef, 0xa3ded8, 0xf1f3ee,
];

static PALETTE: LazyLock<Mutex<[u32; 20]>> = LazyLock::new(|| {
    let mut colors = [0; 20];
    colors[..16].copy_from_slice(&ANSI);
    colors[16..].copy_from_slice(&[0xe2e5df, 0x191c1e, 0xb9d2b4, 0x34413a]);
    Mutex::new(colors)
});

#[derive(serde::Deserialize)]
pub struct Palette {
    background: String,
    foreground: String,
    cursor: String,
    selected: String,
    ansi: [String; 16],
}

pub fn set_palette(palette: Palette) -> Result<()> {
    let mut colors = [0; 20];
    for (slot, value) in colors.iter_mut().zip(palette.ansi.iter().chain([
        &palette.foreground,
        &palette.background,
        &palette.cursor,
        &palette.selected,
    ])) {
        anyhow::ensure!(
            value.len() == 7 && value.starts_with('#'),
            "Invalid theme color"
        );
        *slot = u32::from_str_radix(&value[1..], 16)?;
    }
    *PALETTE.lock().unwrap() = colors;
    for terminal in SESSIONS.lock().unwrap().values().filter_map(Weak::upgrade) {
        terminal.term.lock().set_options(Config::default());
        terminal.events.wake();
    }
    Ok(())
}

fn default_color(index: usize) -> Rgb {
    let palette = *PALETTE.lock().unwrap();
    let value = match index {
        0..16 => palette[index],
        16..232 => {
            let n = index - 16;
            let channel = |n| if n == 0 { 0 } else { 55 + n * 40 };
            (channel(n / 36) << 16 | channel(n / 6 % 6) << 8 | channel(n % 6)) as u32
        }
        232..256 => ((index - 232) as u32 * 10 + 8) * 0x010101,
        256 => palette[16],
        258 => palette[18],
        259..267 => dim(pack(default_color(index - 259))) & 0xffffff,
        267 => palette[15],
        268 => dim(0xff000000 | palette[16]) & 0xffffff,
        _ => palette[17],
    };
    Rgb {
        r: (value >> 16) as u8,
        g: (value >> 8) as u8,
        b: value as u8,
    }
}

fn pack(rgb: Rgb) -> u32 {
    0xff000000 | u32::from(rgb.r) << 16 | u32::from(rgb.g) << 8 | u32::from(rgb.b)
}

fn dim(color: u32) -> u32 {
    0xff000000 | (((color & 0xfefefe) >> 1) + ((color & 0xfcfcfc) >> 2))
}

fn resolve(color: Color, colors: &Colors) -> u32 {
    let index = match color {
        Color::Spec(rgb) => return pack(rgb),
        Color::Named(name) => name as usize,
        Color::Indexed(index) => index.into(),
    };
    pack(colors[index].unwrap_or_else(|| default_color(index)))
}

#[repr(C)]
pub struct Cell {
    code: u32,
    foreground: u32,
    background: u32,
    underline: u32,
    marks_start: u32,
    marks_len: u16,
    style: u16,
}

struct Snapshot {
    cells: Vec<Cell>,
    marks: Vec<u32>,
}

#[repr(C)]
pub struct Frame {
    columns: u32,
    rows: u32,
    background: u32,
    cursor_x: i32,
    cursor_y: i32,
    cursor_shape: u32,
    cursor_color: u32,
    cursor_blinks: u32,
    cells: *const Cell,
    marks: *const u32,
    owner: *mut Snapshot,
}

pub struct View(Arc<Terminal>);

#[unsafe(no_mangle)]
extern "C" fn batik_terminal_attach(id: u32, context: *mut c_void, wake: WakeFn) -> *mut View {
    let Some(terminal) = SESSIONS.lock().unwrap().get(&id).and_then(Weak::upgrade) else {
        return std::ptr::null_mut();
    };
    *terminal.events.observer.lock().unwrap() = Some((context as usize, wake));
    Box::into_raw(Box::new(View(terminal)))
}

// All view calls use a non-null handle owned by the QQuickItem. Qt synchronizes
// updatePaintNode with the GUI thread, which owns attachment and destruction.
#[unsafe(no_mangle)]
unsafe extern "C" fn batik_terminal_detach(view: *mut View) {
    let view = unsafe { Box::from_raw(view) };
    *view.0.events.observer.lock().unwrap() = None;
}

#[unsafe(no_mangle)]
unsafe extern "C" fn batik_terminal_resize(
    view: &View,
    columns: u16,
    rows: u16,
    px_width: u16,
    px_height: u16,
) -> bool {
    let size = WindowSize {
        num_cols: columns.clamp(2, 1024),
        num_lines: rows.clamp(1, 512),
        cell_width: px_width.max(1),
        cell_height: px_height.max(1),
    };
    {
        let mut last = view.0.events.size.lock().unwrap();
        if (
            size.num_cols,
            size.num_lines,
            size.cell_width,
            size.cell_height,
        ) == (
            last.num_cols,
            last.num_lines,
            last.cell_width,
            last.cell_height,
        ) {
            return true;
        }
        let Some(mut term) = view.0.term.try_lock_unfair() else {
            return false;
        };
        term.resize(Size(size));
        *last = size;
    }
    view.0.events.send(Msg::Resize(size));
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn batik_terminal_modes(view: &View) -> u32 {
    view.0.term.lock().mode().bits()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn batik_terminal_exit_status(view: &View, status: &mut i32) -> bool {
    if view.0.events.exited.load(Ordering::Acquire) {
        *status = view.0.events.status.load(Ordering::Relaxed);
        true
    } else {
        false
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn batik_terminal_cursor_position(view: &View, x: &mut i32, y: &mut i32) -> bool {
    let term = view.0.term.lock();
    let content = term.renderable_content();
    let Some(point) = point_to_viewport(content.display_offset, content.cursor.point)
        .filter(|point| point.line < term.screen_lines())
    else {
        return false;
    };
    *x = point.column.0 as i32;
    *y = point.line as i32;
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn batik_terminal_input(view: &View, bytes: *const u8, len: usize, scroll: bool) {
    let bytes = unsafe { std::slice::from_raw_parts(bytes, len) };
    if scroll {
        let mut term = view.0.term.lock();
        if term.grid().display_offset() != 0 {
            term.scroll_display(Scroll::Bottom);
        }
        if term.selection.take().is_some() {
            view.0.events.wake();
        }
    }
    view.0.events.write(bytes.to_vec());
}

#[unsafe(no_mangle)]
unsafe extern "C" fn batik_terminal_scroll(view: &View, lines: i32) {
    view.0.term.lock().scroll_display(Scroll::Delta(lines));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn batik_terminal_select(
    view: &View,
    action: u32,
    column: u32,
    row: u32,
    right_half: bool,
) {
    let mut term = view.0.term.lock();
    let viewport = Point::new(
        (row as usize).min(term.screen_lines() - 1),
        Column((column as usize).min(term.columns() - 1)),
    );
    let point = viewport_to_point(term.grid().display_offset(), viewport);
    let side = if right_half { Side::Right } else { Side::Left };
    match action {
        0 => term.selection = None,
        1 => term.selection = Some(Selection::new(SelectionType::Simple, point, side)),
        2 => {
            if let Some(selection) = &mut term.selection {
                selection.update(point, side);
            }
        }
        3 => term.selection = Some(Selection::new(SelectionType::Semantic, point, side)),
        _ => {}
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn batik_terminal_copy(view: &View, context: *mut c_void, use_text: TextFn) {
    let text = view.0.term.lock().selection_to_string();
    if let Some(text) = text {
        use_text(context, text.as_ptr(), text.len());
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn batik_terminal_clipboard(view: &View, context: *mut c_void, use_text: TextFn) {
    let text = view.0.events.clipboard.lock().unwrap().take();
    if let Some(text) = text {
        use_text(context, text.as_ptr(), text.len());
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn batik_terminal_frame(view: &View, output: *mut Frame) -> bool {
    let Some(term) = view.0.term.try_lock_unfair() else {
        return false;
    };
    let columns = term.columns() as u32;
    let rows = term.screen_lines() as u32;
    let content = term.renderable_content();
    let background = resolve(Color::Named(NamedColor::Background), content.colors);
    let cursor_color = resolve(Color::Named(NamedColor::Cursor), content.colors);
    let viewport_cursor = point_to_viewport(content.display_offset, content.cursor.point);
    let cursor_shape = if viewport_cursor.is_none_or(|point| point.line >= rows as usize) {
        0
    } else {
        match content.cursor.shape {
            CursorShape::Hidden => 0,
            CursorShape::Block => 1,
            CursorShape::Underline => 2,
            CursorShape::Beam => 3,
            CursorShape::HollowBlock => 4,
        }
    };
    let mut snapshot = Box::new(Snapshot {
        cells: Vec::with_capacity((columns * rows) as usize),
        marks: Vec::new(),
    });
    // GridIterator starts immediately before the first visible cell.
    for indexed in content.display_iter {
        let cell = indexed.cell;
        let flags = cell.flags;
        let mut foreground = resolve(cell.fg, content.colors);
        let mut cell_background = resolve(cell.bg, content.colors);
        if flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut foreground, &mut cell_background);
        }
        if flags.contains(Flags::DIM) {
            foreground = dim(foreground);
        }
        if content
            .selection
            .is_some_and(|selection| selection.contains(indexed.point))
        {
            cell_background = 0xff000000 | PALETTE.lock().unwrap()[19];
        }
        let hidden = flags
            .intersects(Flags::HIDDEN | Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER);
        let marks_start = snapshot.marks.len() as u32;
        if let Some(marks) = cell.zerowidth().filter(|_| !hidden) {
            snapshot
                .marks
                .extend(marks.iter().take(u16::MAX.into()).map(|c| *c as u32));
        }
        snapshot.cells.push(Cell {
            code: if hidden { 0 } else { cell.c as u32 },
            foreground,
            background: cell_background,
            underline: cell
                .underline_color()
                .map_or(foreground, |c| resolve(c, content.colors)),
            marks_start,
            marks_len: (snapshot.marks.len() as u32 - marks_start) as u16,
            style: flags.bits(),
        });
    }
    debug_assert_eq!(snapshot.cells.len(), (columns * rows) as usize);
    let frame = Frame {
        columns,
        rows,
        background,
        cursor_color,
        cursor_shape,
        cursor_blinks: u32::from(term.cursor_style().blinking),
        cursor_x: viewport_cursor.map_or(-1, |p| p.column.0 as i32),
        cursor_y: viewport_cursor.map_or(-1, |p| p.line as i32),
        cells: snapshot.cells.as_ptr(),
        marks: snapshot.marks.as_ptr(),
        owner: Box::into_raw(snapshot),
    };
    unsafe { output.write(frame) };
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn batik_terminal_free_frame(frame: &mut Frame) {
    if !frame.owner.is_null() {
        drop(unsafe { Box::from_raw(frame.owner) });
        frame.owner = std::ptr::null_mut();
    }
}

unsafe extern "C" {
    fn batik_register_terminal_item();
}

pub fn register_item() {
    unsafe { batik_register_terminal_item() };
}

#[cfg(all(test, unix))]
impl Session {
    pub fn write_input(&self, bytes: &[u8]) {
        self.terminal.events.write(bytes.to_vec());
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::{
        mem::MaybeUninit,
        thread,
        time::{Duration, Instant},
    };

    use super::*;

    #[test]
    fn transcript_keeps_split_ansi_colors_and_ignores_other_controls() {
        let mut transcript = Transcript::default();
        transcript.append("\x1b[38;2;12;", None);
        transcript.append("34;56mRed\x1b[2J\x1b]52;c;c2VjcmV0\x07 text\n", None);
        let terminal = &transcript.session.as_ref().unwrap().terminal;
        let term = terminal.term.lock();
        let first = &term.grid()[Point::new(alacritty_terminal::index::Line(0), Column(0))];
        assert_eq!(first.c, 'R');
        assert_eq!(resolve(first.fg, term.colors()), 0xff0c2238);
        assert!(terminal.events.clipboard.lock().unwrap().is_none());
    }

    #[test]
    #[cfg(unix)]
    fn pty_resize_input_and_unicode_truecolor_snapshot() -> Result<()> {
        let root = tempfile::tempdir()?;
        let script = r#"stty -echo; printf 'ready\n'; read -r line; stty size; printf '\033[38;2;12;34;56m界e\314\201 %s\033[0m\n' "$line""#;
        let session = Session::start(
            root.path(),
            Some(("/bin/sh".into(), vec!["-c".into(), script.into()])),
        )?;
        let view = View(session.terminal.clone());
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut sent = false;
        loop {
            let mut frame = MaybeUninit::uninit();
            let mut frame = unsafe {
                if !batik_terminal_frame(&view, frame.as_mut_ptr()) {
                    assert!(Instant::now() < deadline, "PTY never released the grid");
                    thread::sleep(Duration::from_millis(10));
                    continue;
                }
                frame.assume_init()
            };
            let snapshot = unsafe { &*frame.owner };
            let text: String = snapshot
                .cells
                .iter()
                .filter_map(|cell| char::from_u32(cell.code))
                .collect();
            if session.exit_status() == Some(0) && text.contains("entered") {
                assert!(text.contains("9 41"), "{text}");
                let wide = snapshot
                    .cells
                    .iter()
                    .find(|cell| cell.code == '界' as u32)
                    .unwrap();
                assert_eq!(wide.foreground, 0xff0c2238);
                assert_ne!(wide.style & Flags::WIDE_CHAR.bits(), 0);
                let combined = snapshot
                    .cells
                    .iter()
                    .find(|cell| cell.marks_len != 0)
                    .unwrap();
                assert_eq!(combined.code, 'e' as u32);
                assert_eq!(
                    snapshot.marks[combined.marks_start as usize],
                    '\u{301}' as u32
                );
                unsafe { batik_terminal_free_frame(&mut frame) };
                return Ok(());
            }
            unsafe { batik_terminal_free_frame(&mut frame) };
            if !sent
                && text.contains("ready")
                && unsafe { batik_terminal_resize(&view, 41, 9, 8, 18) }
            {
                session.write_input(b"entered\r");
                sent = true;
            }
            assert!(Instant::now() < deadline, "PTY stalled with {text:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }
}
