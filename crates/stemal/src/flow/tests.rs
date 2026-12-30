use super::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// Efectos que ocurren «en el mundo» en un instante del reloj virtual.
#[derive(Clone, Debug)]
enum Event {
    Foreground(isize),
    Pid(u32),
    Uipi(Uipi),
    /// Otra aplicación copia este texto.
    ForeignCopy(String),
    /// Una tecla queda pulsada durante `ms` milisegundos.
    KeyHeld(u16, u64),
    /// El portapapeles está ocupado en las próximas `n` lecturas.
    Busy(u32),
}

#[derive(Clone, Copy, Debug)]
enum WriteFault {
    Busy,
    Failed,
    /// Falla tras vaciar: el portapapeles queda vacío.
    DirtyAfterEmpty,
}

/// Escritorio simulado: una aplicación de destino con selección, un
/// portapapeles con número de secuencia, un reloj virtual y teclas pulsadas.
struct Fake {
    clock: Cell<u64>,
    foreground: Cell<isize>,
    info: RefCell<WindowInfo>,
    /// tecla → instante (ms) en que se suelta.
    keys_down: RefCell<HashMap<u16, u64>>,
    sent: RefCell<Vec<Vec<KeyEvent>>>,
    sent_at: RefCell<Vec<u64>>,
    send_limit_at: RefCell<HashMap<usize, usize>>,
    timeline: RefCell<Vec<(u64, Event)>>,
    after_send: RefCell<HashMap<usize, Vec<(u64, Event)>>>,
    clip: RefCell<ClipContent>,
    seq: Cell<u32>,
    /// Avance de la secuencia entre leerla abierta y cerrada (+3 medido en Windows 11).
    write_jump: Cell<u32>,
    busy_reads: Cell<u32>,
    too_large: Cell<bool>,
    /// (n.º de escritura, fallo)
    write_fault: Cell<Option<(usize, WriteFault)>>,
    /// (n.º de escritura, texto ajeno que aparece justo antes)
    foreign_before_write: RefCell<Option<(usize, String)>>,
    writes: RefCell<Vec<(String, bool, u64)>>,
    preserved_writes: RefCell<Vec<Vec<ClipboardFormat>>>,
    clears: Cell<usize>,
    write_calls: Cell<usize>,
    // Aplicación de destino
    selection: RefCell<Option<String>>,
    app_is_terminal: Cell<bool>,
    app_copy_delay_ms: Cell<u64>,
    pending_copy: RefCell<Option<(u64, String)>>,
    ctrl: Cell<bool>,
    shift: Cell<bool>,
    interrupted: Cell<u32>,
    quoted_inserts: Cell<u32>,
    pasted: RefCell<Vec<String>>,
    logs: RefCell<Vec<String>>,
}

const TARGET: isize = 0x1234;

fn info(class: &str, exe: &str) -> WindowInfo {
    WindowInfo {
        pid: 4242,
        class_name: Some(class.into()),
        exe_name: Some(exe.into()),
        uipi: Uipi::Allowed,
    }
}

impl Fake {
    fn new(selection: Option<&str>, previous: ClipContent) -> Fake {
        Fake {
            clock: Cell::new(0),
            foreground: Cell::new(TARGET),
            info: RefCell::new(info("Notepad", "notepad.exe")),
            keys_down: RefCell::new(HashMap::new()),
            sent: RefCell::new(Vec::new()),
            sent_at: RefCell::new(Vec::new()),
            send_limit_at: RefCell::new(HashMap::new()),
            timeline: RefCell::new(Vec::new()),
            after_send: RefCell::new(HashMap::new()),
            clip: RefCell::new(previous),
            seq: Cell::new(1),
            write_jump: Cell::new(0),
            busy_reads: Cell::new(0),
            too_large: Cell::new(false),
            write_fault: Cell::new(None),
            foreign_before_write: RefCell::new(None),
            writes: RefCell::new(Vec::new()),
            preserved_writes: RefCell::new(Vec::new()),
            clears: Cell::new(0),
            write_calls: Cell::new(0),
            selection: RefCell::new(selection.map(String::from)),
            app_is_terminal: Cell::new(false),
            app_copy_delay_ms: Cell::new(20),
            pending_copy: RefCell::new(None),
            ctrl: Cell::new(false),
            shift: Cell::new(false),
            interrupted: Cell::new(0),
            quoted_inserts: Cell::new(0),
            pasted: RefCell::new(Vec::new()),
            logs: RefCell::new(Vec::new()),
        }
    }
    fn terminal(self, class: &str, exe: &str) -> Fake {
        *self.info.borrow_mut() = info(class, exe);
        self.app_is_terminal.set(true);
        self
    }
    fn set_clip(&self, c: ClipContent) {
        *self.clip.borrow_mut() = c;
        self.seq.set(self.seq.get() + 1);
    }
    fn at(&self, ms: u64, e: Event) {
        self.timeline.borrow_mut().push((ms, e));
    }
    /// Programa efectos relativos al envío n.º `n` (1-based).
    fn after_send(&self, n: usize, delay_ms: u64, e: Event) {
        self.after_send
            .borrow_mut()
            .entry(n)
            .or_default()
            .push((delay_ms, e));
    }
    fn hold(&self, vk: u16, until: u64) {
        self.keys_down.borrow_mut().insert(vk, until);
    }
    fn apply(&self, e: Event) {
        match e {
            Event::Foreground(w) => self.foreground.set(w),
            Event::Pid(p) => self.info.borrow_mut().pid = p,
            Event::Uipi(u) => self.info.borrow_mut().uipi = u,
            Event::ForeignCopy(t) => self.set_clip(ClipContent::Text(t)),
            Event::KeyHeld(vk, ms) => self.hold(vk, self.clock.get() + ms),
            Event::Busy(n) => self.busy_reads.set(n),
        }
    }
    fn fire_due(&self) {
        loop {
            let due = {
                let mut t = self.timeline.borrow_mut();
                let now = self.clock.get();
                t.iter()
                    .position(|(at, _)| *at <= now)
                    .map(|i| t.remove(i).1)
            };
            match due {
                Some(e) => self.apply(e),
                None => break,
            }
        }
    }
    fn apply_pending(&self) {
        let due = matches!(&*self.pending_copy.borrow(), Some((at, _)) if *at <= self.clock.get());
        if due {
            let (_, text) = self.pending_copy.borrow_mut().take().unwrap();
            self.set_clip(ClipContent::Text(text));
        }
    }
    fn cfg(&self) -> FlowConfig {
        FlowConfig {
            timing: Timing::default(),
            hotkey_vk: 0x41,
        }
    }
    fn clip_text(&self) -> Option<String> {
        match &*self.clip.borrow() {
            ClipContent::Text(t) => Some(t.clone()),
            _ => None,
        }
    }
    fn logged(&self, stage: &str) -> bool {
        self.logs.borrow().iter().any(|l| l.starts_with(stage))
    }
    fn pastes(&self) -> Vec<String> {
        self.pasted.borrow().clone()
    }
    fn do_paste(&self) {
        self.apply_pending();
        if let ClipContent::Text(t) = self.clip.borrow().clone() {
            self.pasted.borrow_mut().push(t.clone());
            *self.selection.borrow_mut() = Some(t);
        }
    }
}

impl Desktop for Fake {
    fn foreground(&self) -> Option<WindowId> {
        Some(self.foreground.get()).filter(|w| *w != 0)
    }
    fn window_info(&self, _w: WindowId) -> WindowInfo {
        self.info.borrow().clone()
    }
    fn key_is_down(&self, vk: u16) -> bool {
        self.keys_down
            .borrow()
            .get(&vk)
            .map(|until| *until > self.clock.get())
            .unwrap_or(false)
    }
    fn send_keys(&self, events: &[KeyEvent]) -> usize {
        self.sent.borrow_mut().push(events.to_vec());
        self.sent_at.borrow_mut().push(self.clock.get());
        let n = self.sent.borrow().len();
        let count = self
            .send_limit_at
            .borrow()
            .get(&n)
            .map(|l| (*l).min(events.len()))
            .unwrap_or(events.len());
        for e in &events[..count] {
            match (e.vk, e.up) {
                (VK_LCONTROL, up) | (VK_RCONTROL, up) => self.ctrl.set(!up),
                (VK_LSHIFT, up) | (VK_RSHIFT, up) => self.shift.set(!up),
                (VK_C, false) if self.ctrl.get() => {
                    if self.app_is_terminal.get() && !self.shift.get() {
                        self.interrupted.set(self.interrupted.get() + 1); // Ctrl+C = SIGINT
                    } else if !self.shift.get() || self.app_is_terminal.get() {
                        if let Some(s) = self.selection.borrow().clone() {
                            *self.pending_copy.borrow_mut() =
                                Some((self.clock.get() + self.app_copy_delay_ms.get(), s));
                        }
                    }
                }
                (VK_V, false) if self.ctrl.get() => {
                    if self.app_is_terminal.get() && !self.shift.get() {
                        self.quoted_inserts.set(self.quoted_inserts.get() + 1); // quoted-insert
                    } else if self.app_is_terminal.get() || !self.shift.get() {
                        self.do_paste();
                    }
                }
                (VK_INSERT, false) if self.shift.get() && !self.ctrl.get() => self.do_paste(),
                _ => {}
            }
        }
        if let Some(effects) = self.after_send.borrow_mut().remove(&n) {
            for (delay, e) in effects {
                if delay == 0 {
                    self.apply(e);
                } else {
                    self.at(self.clock.get() + delay, e);
                }
            }
        }
        count
    }
    fn clipboard_sequence(&self) -> u32 {
        self.apply_pending();
        self.seq.get()
    }
    fn clipboard_snapshot(&self) -> Result<Snapshot, ClipError> {
        self.apply_pending();
        if self.busy_reads.get() > 0 {
            self.busy_reads.set(self.busy_reads.get() - 1);
            return Err(ClipError::Busy);
        }
        let content = if self.too_large.get() {
            ClipContent::Unpreservable
        } else {
            self.clip.borrow().clone()
        };
        Ok(Snapshot {
            content,
            seq: self.seq.get(),
        })
    }
    fn clipboard_text_snapshot(&self) -> Result<Snapshot, ClipError> {
        self.apply_pending();
        if self.busy_reads.get() > 0 {
            self.busy_reads.set(self.busy_reads.get() - 1);
            return Err(ClipError::Busy);
        }
        let content = if self.too_large.get() {
            ClipContent::TooLarge
        } else {
            match &*self.clip.borrow() {
                ClipContent::Text(t) => ClipContent::Text(t.clone()),
                ClipContent::Preserved { text: Some(t), .. } => ClipContent::Text(t.clone()),
                ClipContent::Empty => ClipContent::Empty,
                _ => ClipContent::Other,
            }
        };
        Ok(Snapshot {
            content,
            seq: self.seq.get(),
        })
    }
    fn clipboard_write_text(
        &self,
        text: &str,
        expect: &Expect,
        transient: bool,
    ) -> Result<Written, ClipError> {
        self.apply_pending();
        let n = self.write_calls.get() + 1;
        self.write_calls.set(n);
        let foreign = self.foreign_before_write.borrow().clone();
        if let Some((at, foreign_text)) = foreign {
            if at == n {
                self.foreign_before_write.borrow_mut().take();
                self.set_clip(ClipContent::Text(foreign_text));
            }
        }
        let fault = self
            .write_fault
            .get()
            .filter(|(at, _)| *at == n)
            .map(|(_, f)| f);
        if let Some(WriteFault::Busy) = fault {
            return Err(ClipError::Busy);
        }
        if !expect.holds(self.seq.get(), &self.clip.borrow()) {
            return Err(ClipError::Changed);
        }
        match fault {
            Some(WriteFault::Failed) => {
                return Err(ClipError::Failed("injected".into()));
            }
            Some(WriteFault::DirtyAfterEmpty) => {
                self.set_clip(ClipContent::Empty);
                return Err(ClipError::Dirty(self.seq.get()));
            }
            _ => {}
        }
        self.set_clip(ClipContent::Text(text.to_string()));
        let open = self.seq.get();
        self.seq.set(open + self.write_jump.get());
        self.writes
            .borrow_mut()
            .push((text.to_string(), transient, self.clock.get()));
        Ok(Written {
            open,
            closed: self.seq.get(),
        })
    }
    fn clipboard_write_preserved(
        &self,
        formats: &[ClipboardFormat],
        expect: &Expect,
    ) -> Result<Written, ClipError> {
        self.apply_pending();
        if !expect.holds(self.seq.get(), &self.clip.borrow()) {
            return Err(ClipError::Changed);
        }
        self.preserved_writes.borrow_mut().push(formats.to_vec());
        let text = match &*self.clip.borrow() {
            ClipContent::Preserved { text, .. } => text.clone(),
            _ => None,
        };
        // El contenido restaurado es el conservado; el texto asociado se
        // recupera del formato de texto si lo hay (como haría Windows).
        let text = text.or_else(|| {
            formats.iter().find(|f| f.id == 13).and_then(|f| {
                let units: Vec<u16> = f
                    .bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .take_while(|u| *u != 0)
                    .collect();
                String::from_utf16(&units).ok()
            })
        });
        self.set_clip(ClipContent::Preserved {
            text,
            formats: formats.to_vec(),
        });
        let open = self.seq.get();
        self.seq.set(open + self.write_jump.get());
        Ok(Written {
            open,
            closed: self.seq.get(),
        })
    }
    fn clipboard_clear(&self, expect: &Expect) -> Result<Written, ClipError> {
        self.apply_pending();
        if !expect.holds(self.seq.get(), &self.clip.borrow()) {
            return Err(ClipError::Changed);
        }
        self.clears.set(self.clears.get() + 1);
        self.set_clip(ClipContent::Empty);
        Ok(Written {
            open: self.seq.get(),
            closed: self.seq.get(),
        })
    }
    fn sleep_ms(&self, ms: u64) {
        self.clock.set(self.clock.get() + ms);
        self.fire_due();
    }
    fn now_ms(&self) -> u64 {
        self.clock.get()
    }
    fn log(&self, stage: &str, detail: &str) {
        self.logs.borrow_mut().push(format!("{stage} {detail}"));
    }
}

fn text(s: &str) -> ClipContent {
    ClipContent::Text(s.to_string())
}

/// Imagen conservada (CF_DIBV5) sin texto asociado.
fn image() -> ClipContent {
    ClipContent::Preserved {
        text: None,
        formats: vec![ClipboardFormat {
            id: 17,
            bytes: vec![1, 2, 3, 4],
        }],
    }
}

/// Archivos conservados (CF_HDROP + Preferred DropEffect de cortar).
fn files() -> ClipContent {
    ClipContent::Preserved {
        text: None,
        formats: vec![
            ClipboardFormat {
                id: 15,
                bytes: vec![5, 6, 7],
            },
            ClipboardFormat {
                id: 0xC010,
                bytes: 2u32.to_le_bytes().to_vec(),
            },
        ],
    }
}

fn k(vk: u16, up: bool) -> KeyEvent {
    KeyEvent { vk, up }
}

// ---------- Expect ----------

#[test]
fn expect_seq_is_exact() {
    let e = Expect::Seq(10);
    assert!(e.holds(10, &ClipContent::Empty));
    assert!(!e.holds(11, &ClipContent::Empty));
}

#[test]
fn expect_ours_accepts_own_jump_and_slack_but_requires_same_text() {
    let e = Expect::Ours {
        first: 341,
        last: 344,
        text: "x".into(),
    };
    assert!(e.holds(341, &text("x")));
    assert!(e.holds(344, &text("x")));
    assert!(e.holds(344 + SEQ_SLACK, &text("x")));
    assert!(!e.holds(344 + SEQ_SLACK + 1, &text("x")));
    assert!(!e.holds(340, &text("x")));
    assert!(
        !e.holds(344, &text("otro")),
        "dentro del margen pero con otro texto: ajeno"
    );
    assert!(!e.holds(344, &ClipContent::Empty));
}

#[test]
fn expect_ours_handles_counter_wraparound() {
    let e = Expect::Ours {
        first: u32::MAX - 1,
        last: 1,
        text: "x".into(),
    };
    assert!(e.holds(u32::MAX, &text("x")));
    assert!(e.holds(2, &text("x")));
    assert!(!e.holds(100, &text("x")));
}

// ---------- terminal ----------

#[test]
fn terminal_detection_by_class_and_executable() {
    assert!(is_terminal(&info("ConsoleWindowClass", "conhost.exe")));
    assert!(is_terminal(&info(
        "CASCADIA_HOSTING_WINDOW_CLASS",
        "WindowsTerminal.exe"
    )));
    assert!(is_terminal(&info("SomethingElse", "PowerShell.EXE")));
    assert!(is_terminal(&info("mintty", "x.exe")));
    assert!(is_terminal(&info("vte", "x.exe")));
    assert!(!is_terminal(&info("Notepad", "notepad.exe")));
    assert!(!is_terminal(&info("Chrome_WidgetWin_1", "chrome.exe")));
}

#[test]
fn terminal_detection_has_no_substring_false_positives() {
    // Antes: `vte` por subcadena y `windows.ui.core.corewindow` casaban con apps normales.
    assert!(!is_terminal(&info("DevTextBox", "devtool.exe")));
    assert!(!is_terminal(&info(
        "Windows.UI.Core.CoreWindow",
        "calculator.exe"
    )));
    assert!(!is_terminal(&info("Windows.UI.Core.CoreWindow", "x.exe")));
    assert!(!is_terminal(&info("MyConsoleWindowClassPlus", "app.exe")));
}

#[test]
fn unidentifiable_window_is_a_terminal_but_known_editor_classes_are_not() {
    let mut i = info("Notepad", "notepad.exe");
    i.class_name = None;
    assert!(is_terminal(&i), "sin clase: terminal");
    // Clase conocida, ejecutable desconocido.
    let mut i = info("Chrome_WidgetWin_1", "chrome.exe");
    i.exe_name = None;
    assert!(!is_terminal(&i), "clase de navegador: no es terminal");
    let mut i = info("OpusApp", "winword.exe");
    i.pid = 0;
    assert!(!is_terminal(&i));
    let mut i = info("RareClass", "x.exe");
    i.exe_name = None;
    assert!(
        is_terminal(&i),
        "clase desconocida y sin ejecutable: terminal"
    );
}

#[test]
fn chords_match_the_python_sequences_with_left_keys() {
    assert_eq!(
        copy_chord(false, &[]),
        vec![
            k(VK_LCONTROL, false),
            k(VK_C, false),
            k(VK_C, true),
            k(VK_LCONTROL, true)
        ]
    );
    assert_eq!(
        copy_chord(true, &[VK_LMENU]),
        vec![
            k(VK_LMENU, true),
            k(VK_LCONTROL, false),
            k(VK_LSHIFT, false),
            k(VK_C, false),
            k(VK_C, true),
            k(VK_LSHIFT, true),
            k(VK_LCONTROL, true)
        ]
    );
    assert_eq!(
        paste_chord(PasteKeys::CtrlV, &[]),
        vec![
            k(VK_LCONTROL, false),
            k(VK_V, false),
            k(VK_V, true),
            k(VK_LCONTROL, true)
        ]
    );
    assert_eq!(
        paste_chord(PasteKeys::CtrlShiftV, &[]),
        vec![
            k(VK_LCONTROL, false),
            k(VK_LSHIFT, false),
            k(VK_V, false),
            k(VK_V, true),
            k(VK_LSHIFT, true),
            k(VK_LCONTROL, true)
        ]
    );
    assert_eq!(
        paste_chord(PasteKeys::ShiftInsert, &[]),
        vec![
            k(VK_LSHIFT, false),
            k(VK_INSERT, false),
            k(VK_INSERT, true),
            k(VK_LSHIFT, true)
        ]
    );
}

#[test]
fn paste_keys_are_symmetric_with_copy() {
    assert_eq!(
        paste_keys(&info("Notepad", "notepad.exe"), false),
        PasteKeys::CtrlV
    );
    assert_eq!(
        paste_keys(&info("mintty", "mintty.exe"), true),
        PasteKeys::CtrlShiftV
    );
    assert_eq!(
        paste_keys(&info("PuTTY", "PuTTY.exe"), true),
        PasteKeys::ShiftInsert
    );
}

// ---------- captura ----------

#[test]
fn capture_copies_in_one_send_and_restores_previous_text() {
    let d = Fake::new(Some("Holaa mundo"), text("previo"));
    let cap = capture(&d, TARGET, &d.cfg()).unwrap();
    assert_eq!(cap.text, "Holaa mundo");
    assert_eq!(cap.pid, 4242);
    assert_eq!(d.sent.borrow().len(), 1, "el acorde va en una sola llamada");
    assert_eq!(d.sent.borrow()[0], copy_chord(false, &[]));
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
}

#[test]
fn capture_synchronizes_without_fixed_sleep_when_app_is_fast() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.app_copy_delay_ms.set(0);
    capture(&d, TARGET, &d.cfg()).unwrap();
    assert!(
        d.clock.get() < 20,
        "no debe esperar de más: {} ms",
        d.clock.get()
    );
}

#[test]
fn terminal_uses_ctrl_shift_c_and_never_plain_ctrl_c() {
    let d = Fake::new(Some("Holaa"), text("previo"))
        .terminal("CASCADIA_HOSTING_WINDOW_CLASS", "WindowsTerminal.exe");
    let cap = capture(&d, TARGET, &d.cfg()).unwrap();
    assert_eq!(cap.text, "Holaa");
    assert_eq!(d.sent.borrow()[0], copy_chord(true, &[]));
    assert_eq!(d.interrupted.get(), 0);
}

#[test]
fn unknown_window_class_falls_back_to_terminal_chord() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.info.borrow_mut().class_name = None;
    d.app_is_terminal.set(true);
    capture(&d, TARGET, &d.cfg()).unwrap();
    assert_eq!(d.interrupted.get(), 0);
}

#[test]
fn terminal_requires_content_different_from_previous_clipboard() {
    // Heredado del Python: con la selección idéntica al portapapeles previo,
    // la espera agota el plazo (documentado en el README).
    let d = Fake::new(Some("mismo"), text("mismo")).terminal("ConsoleWindowClass", "conhost.exe");
    assert_eq!(capture(&d, TARGET, &d.cfg()), Err(FlowError::CopyNoResult));
    assert_eq!(d.clip_text().as_deref(), Some("mismo"));
}

#[test]
fn non_terminal_accepts_identical_content_because_sequence_changed() {
    let d = Fake::new(Some("mismo"), text("mismo"));
    assert_eq!(capture(&d, TARGET, &d.cfg()).unwrap().text, "mismo");
}

#[test]
fn no_selection_times_out_and_leaves_clipboard_alone() {
    let d = Fake::new(None, text("previo"));
    assert_eq!(capture(&d, TARGET, &d.cfg()), Err(FlowError::CopyNoResult));
    assert!(d.clock.get() >= 650);
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
    assert_eq!(d.seq.get(), 1, "no se ha escrito nada");
}

#[test]
fn elevated_or_unknown_target_is_refused_before_touching_anything() {
    for uipi in [Uipi::Blocked, Uipi::Unknown] {
        let d = Fake::new(Some("Hola"), text("previo"));
        d.info.borrow_mut().uipi = uipi;
        assert_eq!(capture(&d, TARGET, &d.cfg()), Err(FlowError::TargetBlocked));
        assert!(d.sent.borrow().is_empty());
        assert_eq!(d.seq.get(), 1);
    }
}

#[test]
fn foreground_change_is_refused_and_no_target_is_reported() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.foreground.set(0x9999);
    assert_eq!(capture(&d, TARGET, &d.cfg()), Err(FlowError::WindowChanged));
    assert!(d.sent.borrow().is_empty());
    assert_eq!(capture(&d, 0, &d.cfg()), Err(FlowError::NoTarget));
}

#[test]
fn waits_for_hotkey_keys_to_be_released_before_injecting() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.hold(VK_LMENU, 60); // Alt se suelta a los 60 ms
    d.hold(0x41, 40); // tecla A del atajo
    capture(&d, TARGET, &d.cfg()).unwrap();
    assert_eq!(
        d.sent.borrow()[0],
        copy_chord(false, &[]),
        "ya estaban sueltas: sin key-up extra"
    );
}

#[test]
fn waits_for_ctrl_too_so_a_held_ctrl_is_not_released_by_our_chord() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.hold(VK_LCONTROL, 50);
    d.hold(VK_LMENU, 50);
    capture(&d, TARGET, &d.cfg()).unwrap();
    assert!(d.clock.get() >= 50);
    assert_eq!(
        d.sent.borrow()[0],
        copy_chord(false, &[]),
        "ni un key-up de Ctrl previo al acorde"
    );
}

#[test]
fn still_held_keys_are_released_left_and_right_inside_the_same_chord() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.hold(VK_RMENU, u64::MAX); // AltGr
    d.hold(VK_RSHIFT, u64::MAX);
    d.hold(0x41, u64::MAX);
    capture(&d, TARGET, &d.cfg()).unwrap();
    let chord = d.sent.borrow()[0].clone();
    let ups: Vec<u16> = chord.iter().take_while(|e| e.up).map(|e| e.vk).collect();
    assert!(ups.contains(&VK_RMENU) && ups.contains(&VK_RSHIFT) && ups.contains(&0x41));
    assert!(
        !ups.contains(&VK_LMENU),
        "no se suelta la variante que no está pulsada"
    );
    assert!(
        d.clock.get() >= 200,
        "espera como máximo el plazo del Python"
    );
}

#[test]
fn partial_copy_that_lands_restores_clipboard_and_reports_copy_partial() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.send_limit_at.borrow_mut().insert(1, 2); // Ctrl↓ y C↓: la copia llega
    assert_eq!(capture(&d, TARGET, &d.cfg()), Err(FlowError::CopyPartial));
    assert_eq!(
        d.clip_text().as_deref(),
        Some("previo"),
        "el contenido anterior no se pierde"
    );
    let sent = d.sent.borrow();
    assert_eq!(sent.len(), 2, "acorde + limpieza, sin reintento");
    assert_eq!(
        sent[1],
        vec![k(VK_C, true), k(VK_LCONTROL, true)],
        "solo se suelta lo inyectado"
    );
}

#[test]
fn partial_copy_that_never_lands_leaves_clipboard_alone() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.send_limit_at.borrow_mut().insert(1, 1); // solo Ctrl↓
    assert_eq!(capture(&d, TARGET, &d.cfg()), Err(FlowError::CopyPartial));
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
    assert_eq!(d.seq.get(), 1);
    assert_eq!(d.sent.borrow()[1], vec![k(VK_LCONTROL, true)]);
}

#[test]
fn zero_injected_keys_is_reported_and_releases_nothing() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.send_limit_at.borrow_mut().insert(1, 0);
    assert_eq!(
        capture(&d, TARGET, &d.cfg()),
        Err(FlowError::CopyNotInjected)
    );
    assert_eq!(
        d.sent.borrow().len(),
        1,
        "sin limpieza: no se inyectó ninguna tecla"
    );
    assert!(d.logged("SENDINPUT_SHORT"));
}

#[test]
fn busy_clipboard_is_reported_before_sending_any_key() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.busy_reads.set(100);
    assert_eq!(capture(&d, TARGET, &d.cfg()), Err(FlowError::ClipboardBusy));
    assert!(d.sent.borrow().is_empty());
}

#[test]
fn busy_clipboard_right_after_copy_is_retried_by_polling() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.after_send(1, 0, Event::Busy(4)); // la app destino mantiene el portapapeles abierto
    let cap = capture(&d, TARGET, &d.cfg()).unwrap();
    assert_eq!(cap.text, "Hola");
    assert_eq!(
        d.busy_reads.get(),
        0,
        "las cuatro lecturas ocupadas se consumieron sondeando"
    );
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
}

#[test]
fn selection_length_limit_matches_python() {
    let ok = "a".repeat(MAX_SELECTION_CHARS - 1);
    let d = Fake::new(Some(&ok), text("previo"));
    assert!(capture(&d, TARGET, &d.cfg()).is_ok());
    let big = "ñ".repeat(MAX_SELECTION_CHARS);
    let d = Fake::new(Some(&big), text("previo"));
    assert_eq!(capture(&d, TARGET, &d.cfg()), Err(FlowError::TooLong));
    assert_eq!(
        d.clip_text().as_deref(),
        Some("previo"),
        "se restaura aunque sea demasiado larga"
    );
}

#[test]
fn image_previous_clipboard_is_preserved_and_restored_after_capture() {
    // El caso de Ivan: una foto copiada no debe impedir corregir el texto
    // seleccionado, y la foto sigue en el portapapeles al terminar.
    let d = Fake::new(Some("Holaa"), image());
    let cap = capture(&d, TARGET, &d.cfg()).unwrap();
    assert_eq!(cap.text, "Holaa");
    assert_eq!(*d.clip.borrow(), image(), "la imagen se restaura tal cual");
    assert_eq!(d.preserved_writes.borrow().len(), 1);
}

#[test]
fn mixed_text_and_image_clipboard_is_preserved_whole() {
    let mixed = ClipContent::Preserved {
        text: Some("previo".into()),
        formats: vec![
            ClipboardFormat {
                id: 13,
                bytes: "previo\0"
                    .encode_utf16()
                    .flat_map(|u| u.to_le_bytes())
                    .collect(),
            },
            ClipboardFormat {
                id: 17,
                bytes: vec![9, 9, 9],
            },
        ],
    };
    let d = Fake::new(Some("Holaa"), mixed.clone());
    capture(&d, TARGET, &d.cfg()).unwrap();
    assert_eq!(*d.clip.borrow(), mixed, "texto e imagen, no solo el texto");
}

#[test]
fn unpreservable_content_aborts_before_any_key_and_is_left_untouched() {
    let d = Fake::new(Some("Hola"), ClipContent::Unpreservable);
    assert_eq!(
        capture(&d, TARGET, &d.cfg()),
        Err(FlowError::ClipboardUnpreservable)
    );
    assert!(d.sent.borrow().is_empty());
    assert_eq!(*d.clip.borrow(), ClipContent::Unpreservable);
    assert_eq!(d.seq.get(), 1, "ni una escritura");
}

#[test]
fn image_copied_between_capture_and_paste_is_preserved_and_restored() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    *d.clip.borrow_mut() = image(); // el usuario copió una imagen entre medias
    d.seq.set(d.seq.get() + 1);
    replace(&d, &cap.text, "Hola", &cap, &d.cfg()).unwrap();
    assert_eq!(d.pastes(), ["Hola"]);
    assert_eq!(
        *d.clip.borrow(),
        image(),
        "la imagen sigue copiada al final"
    );
}

#[test]
fn files_previous_clipboard_survives_the_whole_replacement() {
    let d = Fake::new(Some("Holaa mundo"), files());
    let cap = captured(&d);
    assert_eq!(*d.clip.borrow(), files());
    replace(&d, &cap.text, "Hola mundo", &cap, &d.cfg()).unwrap();
    assert_eq!(d.pastes(), ["Hola mundo"]);
    assert_eq!(
        *d.clip.borrow(),
        files(),
        "archivos y efecto de cortar restaurados tras pegar"
    );
}

#[test]
fn unpreservable_previous_clipboard_aborts_before_any_key() {
    let d = Fake::new(Some("Hola"), text("enorme"));
    d.too_large.set(true);
    assert_eq!(
        capture(&d, TARGET, &d.cfg()),
        Err(FlowError::ClipboardUnpreservable)
    );
    assert!(d.sent.borrow().is_empty());
    assert_eq!(d.seq.get(), 1);
}

// ---------- captura: la espera de teclas va ANTES de leer el portapapeles ----------

#[test]
fn copy_by_another_app_during_key_wait_is_not_taken_as_selection_nor_overwritten() {
    let d = Fake::new(Some("Seleccion"), text("previo"));
    d.hold(VK_LMENU, 60);
    d.at(30, Event::ForeignCopy("ajeno".into()));
    let cap = capture(&d, TARGET, &d.cfg()).unwrap();
    assert_eq!(cap.text, "Seleccion");
    assert_eq!(
        d.clip_text().as_deref(),
        Some("ajeno"),
        "`previous` se lee tras la espera"
    );
}

#[test]
fn window_switch_during_key_wait_aborts_before_sending_anything() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.hold(VK_LMENU, 60);
    d.at(30, Event::Foreground(0x5555));
    assert_eq!(capture(&d, TARGET, &d.cfg()), Err(FlowError::WindowChanged));
    assert!(d.sent.borrow().is_empty());
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
    assert_eq!(d.seq.get(), 1);
}

#[test]
fn hwnd_reuse_during_key_wait_is_detected_by_pid() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.hold(VK_LMENU, 60);
    d.at(30, Event::Pid(7777)); // mismo HWND, otro proceso
    assert_eq!(capture(&d, TARGET, &d.cfg()), Err(FlowError::WindowChanged));
    assert!(d.sent.borrow().is_empty());
}

#[test]
fn target_becoming_elevated_during_key_wait_is_refused() {
    let d = Fake::new(Some("Hola"), text("previo"));
    d.hold(VK_LMENU, 60);
    d.at(30, Event::Uipi(Uipi::Blocked));
    assert_eq!(capture(&d, TARGET, &d.cfg()), Err(FlowError::TargetBlocked));
    assert!(d.sent.borrow().is_empty());
}

// ---------- sustitución ----------

fn captured(d: &Fake) -> Captured {
    capture(d, TARGET, &d.cfg()).unwrap()
}

#[test]
fn replace_recopies_pastes_and_restores_the_clipboard_without_exclusions() {
    let d = Fake::new(Some("Holaa mundo"), text("previo"));
    let cap = captured(&d);
    let r = replace(&d, &cap.text, "Hola mundo", &cap, &d.cfg()).unwrap();
    assert_eq!(r, Replaced::Pasted);
    assert_eq!(d.pastes(), ["Hola mundo"]);
    assert_eq!(d.selection.borrow().as_deref(), Some("Hola mundo"));
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
    let sent = d.sent.borrow();
    assert_eq!(
        sent.len(),
        3,
        "captura, re-copia y pegado, cada uno en una llamada"
    );
    assert_eq!(sent[2], paste_chord(PasteKeys::CtrlV, &[]));
    let writes = d.writes.borrow();
    let (corrected, restore) = (&writes[writes.len() - 2], &writes[writes.len() - 1]);
    assert_eq!(
        (corrected.0.as_str(), corrected.1),
        ("Hola mundo", true),
        "el texto corregido es transitorio"
    );
    assert_eq!(
        (restore.0.as_str(), restore.1),
        ("previo", false),
        "la restauración NO es transitoria"
    );
}

#[test]
fn replace_with_identical_text_does_nothing() {
    let d = Fake::new(Some("Hola"), text("previo"));
    let cap = captured(&d);
    let before = d.sent.borrow().len();
    assert_eq!(
        replace(&d, "Hola", "Hola", &cap, &d.cfg()).unwrap(),
        Replaced::Unchanged
    );
    assert_eq!(d.sent.borrow().len(), before);
}

#[test]
fn empty_correction_never_pastes_and_never_touches_the_clipboard() {
    let d = Fake::new(Some("Hola"), text("previo"));
    let cap = captured(&d);
    let (sent, seq) = (d.sent.borrow().len(), d.seq.get());
    assert_eq!(
        replace(&d, &cap.text, "", &cap, &d.cfg()),
        Err(FlowError::EmptyCorrection)
    );
    assert_eq!((d.sent.borrow().len(), d.seq.get()), (sent, seq));
    assert!(d.pastes().is_empty());
}

#[test]
fn replace_aborts_when_selection_changed_since_capture() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    *d.selection.borrow_mut() = Some("otra cosa".into());
    assert_eq!(
        replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
        Err(FlowError::SelectionChanged)
    );
    assert!(d.pastes().is_empty());
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
}

#[test]
fn replace_aborts_when_window_changed() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    d.foreground.set(0x7777);
    assert_eq!(
        replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
        Err(FlowError::WindowChanged)
    );
    assert_eq!(d.sent.borrow().len(), 1);
}

#[test]
fn replace_aborts_when_pid_changed_for_same_handle() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    d.info.borrow_mut().pid = 9999;
    assert_eq!(
        replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
        Err(FlowError::WindowChanged)
    );
}

#[test]
fn window_switch_between_recopy_and_paste_restores_clipboard_without_pasting() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d); // envío 1
    d.after_send(2, 0, Event::KeyHeld(VK_LMENU, 60)); // el usuario aún tiene Alt…
    d.after_send(2, 30, Event::Foreground(0x5555)); // …y hace Alt+Tab durante la espera
    assert_eq!(
        replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
        Err(FlowError::WindowChanged)
    );
    assert!(d.pastes().is_empty());
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
    assert_eq!(d.sent.borrow().len(), 2, "no se envía el pegado");
}

#[test]
fn foreign_copy_during_the_wait_before_paste_aborts_and_is_preserved() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    d.after_send(2, 0, Event::KeyHeld(VK_LMENU, 60));
    d.after_send(2, 30, Event::ForeignCopy("ajeno".into()));
    assert_eq!(
        replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
        Err(FlowError::ClipboardChanged)
    );
    assert!(
        d.pastes().is_empty(),
        "no se pega lo que copió otra aplicación"
    );
    assert_eq!(d.sent.borrow().len(), 2);
    assert_eq!(
        d.clip_text().as_deref(),
        Some("ajeno"),
        "la copia ajena no se pisa al restaurar"
    );
    assert!(d.logged("CLIPBOARD_RESTORE_SKIPPED"));
}

#[test]
fn target_becoming_elevated_during_the_wait_before_paste_aborts() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    d.after_send(2, 0, Event::KeyHeld(VK_LMENU, 60));
    d.after_send(2, 30, Event::Uipi(Uipi::Blocked));
    assert_eq!(
        replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
        Err(FlowError::TargetBlocked)
    );
    assert!(d.pastes().is_empty());
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
}

#[test]
fn paste_partial_before_v_is_not_retried_and_clipboard_is_restored_after_settle() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    d.send_limit_at.borrow_mut().insert(3, 1); // solo Ctrl↓
    assert_eq!(
        replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
        Err(FlowError::PastePartial)
    );
    let sent = d.sent.borrow();
    assert_eq!(
        sent.len(),
        4,
        "captura, re-copia, pegado cortado y limpieza; sin reintento"
    );
    assert_eq!(sent[3], vec![k(VK_LCONTROL, true)]);
    assert!(d.pastes().is_empty());
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
    let restored_at = d.writes.borrow().last().unwrap().2;
    assert!(restored_at >= d.sent_at.borrow()[2] + d.cfg().timing.paste_settle_ms);
}

#[test]
fn paste_partial_after_v_down_waits_settle_before_restoring() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    d.send_limit_at.borrow_mut().insert(3, 2); // Ctrl↓ V↓: el pegado llega
    assert_eq!(
        replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
        Err(FlowError::PastePartial)
    );
    assert_eq!(
        d.pastes(),
        ["Hola"],
        "el destino pegó el texto corregido, no el anterior"
    );
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
    let restored_at = d.writes.borrow().last().unwrap().2;
    assert!(restored_at >= d.sent_at.borrow()[2] + d.cfg().timing.paste_settle_ms);
}

#[test]
fn paste_not_injected_at_all_is_reported_and_clipboard_restored() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    d.send_limit_at.borrow_mut().insert(3, 0);
    assert_eq!(
        replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
        Err(FlowError::PasteNotInjected)
    );
    assert_eq!(d.sent.borrow().len(), 3, "sin limpieza: no se inyectó nada");
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
}

#[test]
fn restore_after_paste_is_skipped_if_clipboard_changed_meanwhile() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    // Otra aplicación copia mientras se espera tras el pegado (envío 3).
    d.after_send(3, 50, Event::ForeignCopy("copiado por otro".into()));
    replace(&d, &cap.text, "Hola", &cap, &d.cfg()).unwrap();
    assert_eq!(d.clip_text().as_deref(), Some("copiado por otro"));
    assert!(d.logged("CLIPBOARD_RESTORE_SKIPPED"));
}

#[test]
fn own_write_sequence_jump_is_not_mistaken_for_a_foreign_write() {
    // Windows real: closed = open + 3 en cada escritura nuestra.
    let d = Fake::new(Some("Holaa mundo"), text("previo"));
    d.write_jump.set(3);
    let cap = captured(&d);
    assert_eq!(d.clip_text().as_deref(), Some("previo"));
    assert!(
        !d.logged("CLIPBOARD_RESTORE_SKIPPED"),
        "la restauración tras la copia no se omite"
    );
    replace(&d, &cap.text, "Hola mundo", &cap, &d.cfg()).unwrap();
    assert_eq!(d.pastes(), ["Hola mundo"]);
    assert_eq!(
        d.clip_text().as_deref(),
        Some("previo"),
        "restaurado pese al salto de +3"
    );
    assert!(!d.logged("CLIPBOARD_RESTORE_SKIPPED"));
    assert!(d.logged("CLIPBOARD_WRITE_SEQ open="));
}

#[test]
fn foreign_write_with_other_text_inside_the_slack_is_still_detected() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    d.write_jump.set(3);
    let cap = captured(&d);
    // +1 sobre nuestro último valor: dentro del margen de secuencia, pero otro texto.
    d.after_send(3, 50, Event::ForeignCopy("ajeno".into()));
    replace(&d, &cap.text, "Hola", &cap, &d.cfg()).unwrap();
    assert_eq!(d.clip_text().as_deref(), Some("ajeno"));
    assert!(d.logged("CLIPBOARD_RESTORE_SKIPPED"));
}

#[test]
fn foreign_write_between_read_and_corrected_write_is_caught_under_open() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    // Escrituras: 1 = restauración tras captura, 2 = tras re-copia, 3 = texto corregido.
    *d.foreign_before_write.borrow_mut() = Some((3, "ajeno".into()));
    assert_eq!(
        replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
        Err(FlowError::ClipboardChanged)
    );
    assert_eq!(
        d.clip_text().as_deref(),
        Some("ajeno"),
        "no se destruye el contenido ajeno"
    );
    assert!(d.pastes().is_empty());
}

#[test]
fn write_failures_before_emptying_leave_the_previous_content_untouched() {
    for (fault, expected) in [
        (WriteFault::Busy, FlowError::ClipboardBusy),
        (WriteFault::Failed, FlowError::Clipboard("injected".into())),
    ] {
        let d = Fake::new(Some("Holaa"), text("previo"));
        let cap = captured(&d);
        // Escrituras: 1 = restauración tras captura, 2 = tras re-copia, 3 = texto corregido.
        d.write_fault.set(Some((3, fault)));
        assert_eq!(
            replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
            Err(expected)
        );
        assert_eq!(d.clip_text().as_deref(), Some("previo"));
        assert!(d.pastes().is_empty());
    }
}

#[test]
fn write_failure_after_emptying_restores_the_previous_content_and_never_exposes_text() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    d.write_fault.set(Some((3, WriteFault::DirtyAfterEmpty)));
    assert!(matches!(
        replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
        Err(FlowError::Clipboard(_))
    ));
    assert_eq!(
        d.clip_text().as_deref(),
        Some("previo"),
        "se restaura lo anterior"
    );
    assert!(
        d.writes
            .borrow()
            .iter()
            .all(|(t, transient, _)| t != "Hola" || *transient),
        "el texto corregido nunca se escribe sin exclusiones"
    );
    assert!(d.pastes().is_empty());
}

#[test]
fn unpreservable_clipboard_at_paste_time_aborts_without_writing() {
    let d = Fake::new(Some("Holaa"), text("previo"));
    let cap = captured(&d);
    let writes = d.writes.borrow().len();
    d.too_large.set(true);
    assert_eq!(
        replace(&d, &cap.text, "Hola", &cap, &d.cfg()),
        Err(FlowError::ClipboardUnpreservable)
    );
    assert_eq!(d.writes.borrow().len(), writes);
    assert!(d.pastes().is_empty());
}

#[test]
fn replace_in_terminal_uses_ctrl_shift_c_to_recopy_and_ctrl_shift_v_to_paste() {
    let d = Fake::new(Some("Holaa"), text("previo")).terminal("ConsoleWindowClass", "cmd.exe");
    let cap = captured(&d);
    replace(&d, &cap.text, "Hola", &cap, &d.cfg()).unwrap();
    let sent = d.sent.borrow();
    assert_eq!(sent[1], copy_chord(true, &[]));
    assert_eq!(sent[2], paste_chord(PasteKeys::CtrlShiftV, &[]));
    assert_eq!(
        d.pastes(),
        ["Hola"],
        "el pegado en el terminal llegó de verdad"
    );
    assert_eq!(
        d.quoted_inserts.get(),
        0,
        "nunca un Ctrl+V plano (quoted-insert)"
    );
    assert_eq!(d.interrupted.get(), 0);
}

#[test]
fn replace_in_putty_uses_shift_insert() {
    let d = Fake::new(Some("Holaa"), text("previo")).terminal("PuTTY", "putty.exe");
    let cap = captured(&d);
    replace(&d, &cap.text, "Hola", &cap, &d.cfg()).unwrap();
    assert_eq!(d.sent.borrow()[2], paste_chord(PasteKeys::ShiftInsert, &[]));
    assert_eq!(d.pastes(), ["Hola"]);
}

#[test]
fn timing_overrides_are_bounded() {
    let t = Timing::with_overrides(Some("1500"), Some("300"));
    assert_eq!((t.copy_timeout_ms, t.paste_settle_ms), (1500, 300));
    let d = Timing::default();
    let t = Timing::with_overrides(Some("5"), Some("999999"));
    assert_eq!(
        (t.copy_timeout_ms, t.paste_settle_ms),
        (d.copy_timeout_ms, d.paste_settle_ms)
    );
    let t = Timing::with_overrides(Some("abc"), None);
    assert_eq!(t.copy_timeout_ms, d.copy_timeout_ms);
    assert_eq!(Timing::with_overrides(None, Some("0")).paste_settle_ms, 0);
}

#[test]
fn extended_keys_are_flagged_for_sendinput() {
    for vk in [
        VK_INSERT,
        VK_RMENU,
        VK_RCONTROL,
        VK_LWIN,
        VK_RWIN,
        0x25,
        0x2E,
        0x24,
    ] {
        assert!(is_extended_key(vk), "{vk:#x}");
    }
    for vk in [VK_C, VK_V, VK_LCONTROL, VK_LSHIFT, VK_LMENU, 0x41] {
        assert!(!is_extended_key(vk), "{vk:#x}");
    }
    // Ctrl+Shift+V (terminales) y Shift+Insert no necesitan más que Insert.
    let c = paste_chord(PasteKeys::ShiftInsert, &[]);
    assert!(c.iter().any(|e| is_extended_key(e.vk)));
}
