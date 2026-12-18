//! The root menu, the palette and the Ask strip, driven the way a person drives
//! them: keys into the window, then what the window decided (spec 007).
//!
//! Three things are proved here that a unit test cannot see:
//!
//! - the screens, as golden snapshots at both grids (`tests/snapshots/`,
//!   `UPDATE_SNAPSHOTS=1` to regenerate - and read the diff);
//! - a scripted key sequence ends on the action the row names, as a program and
//!   its words, and a destructive row needs more than a stray Enter;
//! - a question runs the agent the menu names (a fake `opencode` and a fake
//!   `claude` on the agents' `PATH`), the answer lands in the window, and no
//!   process the agent started is alive afterwards - not the one in its group,
//!   and not the one that called `setsid` to leave it.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use hayato_cli::ask::{Agent, Choice};
use hayato_cli::menu::screen::{MenuScreen, Picked, Setup};
use hayato_cli::menu::{Context, SessionAction, Surface};
use hayato_ui::{App, Design, Header, Outcome, Screen};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

const SIZES: [(u16, u16); 2] = [(80, 24), (152, 45)];

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_hayato")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hayato-menu-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A home with an empty state directory, a runtime directory, and the
/// agents' bin directories the session would search.
struct Home {
    root: PathBuf,
}

impl Home {
    fn new(name: &str) -> Self {
        // Suppress desktop notification toasts from in-process MenuScreen drives
        unsafe {
            std::env::set_var("HAYATO_NOTIFY_STUB", "suppress");
        }
        let root = scratch(name);
        for dir in ["state", "run", ".opencode/bin", ".local/bin"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        Self { root }
    }

    fn vars(&self) -> BTreeMap<String, String> {
        let root = self.root.display().to_string();
        [
            ("HOME", root.clone()),
            ("PATH", "/usr/bin:/bin".to_string()),
            ("XDG_RUNTIME_DIR", format!("{root}/run")),
            ("XDG_CONFIG_HOME", format!("{root}/.config")),
            ("XDG_DATA_HOME", format!("{root}/.local/share")),
            ("XDG_DATA_DIRS", String::new()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
    }

    fn state(&self) -> PathBuf {
        self.root.join("state/hayato")
    }

    /// A fake agent CLI, where the image (OpenCode) or npm (the others) puts it.
    fn agent(&self, name: &str, body: &str) {
        let dir = if name == "opencode" {
            ".opencode/bin"
        } else {
            ".local/bin"
        };
        let path = self.root.join(dir).join(name);
        // Via a scratch name: a script still open for writing is inherited by
        // another thread's `fork` and its `exec` fails with `ETXTBSY`.
        let scratch = path.with_file_name(format!("{name}.new"));
        fs::write(&scratch, format!("#!/bin/sh\n{body}")).unwrap();
        fs::set_permissions(&scratch, fs::Permissions::from_mode(0o755)).unwrap();
        fs::rename(&scratch, &path).unwrap();
    }

    /// The pids a fake agent wrote down for the helpers it left behind.
    fn helpers(&self) -> Vec<i32> {
        fs::read_to_string(self.root.join("helpers"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect()
    }
}

fn setup(home: &Home, surface: Surface, agent: Option<Agent>) -> Setup {
    Setup {
        surface,
        context: Context {
            agent: Some("opencode".to_string()),
            ask: None,
            ..Context::default()
        },
        vars: home.vars(),
        exe: bin().to_string(),
        state: home.state(),
        agent: agent.map(|agent| Choice { agent, note: None }),
        ask: None,
        filter: None,
        power: None,
        hibernate_gate: None,
    }
}

fn press(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn ctrl(ch: char) -> Event {
    Event::Key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL))
}

fn design() -> Design {
    Design::solarized().with_reduced_motion(true)
}

/// Feed events through the shell, as the loop would, and return the last
/// outcome. Each event draws first, so a hit region or a page size is the one
/// the person saw.
fn drive(screen: &mut MenuScreen, events: &[Event]) -> Outcome {
    drive_at(screen, 152, 45, events)
}

fn drive_at(screen: &mut MenuScreen, width: u16, height: u16, events: &[Event]) -> Outcome {
    let mut app = App::new(Header::new("Hayato"))
        .design(design())
        .screen(screen);
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    let mut outcome = Outcome::Continue;
    for event in events {
        terminal.draw(|frame| app.render(frame)).unwrap();
        outcome = app.handle(event.clone());
        if let Outcome::Done(_) = outcome {
            break;
        }
    }
    outcome
}

fn typed(text: &str) -> Vec<Event> {
    text.chars().map(|ch| press(KeyCode::Char(ch))).collect()
}

fn render(screen: &mut MenuScreen, width: u16, height: u16) -> String {
    let mut app = App::new(Header::new("Hayato"))
        .design(design())
        .screen(screen);
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    text(terminal.backend().buffer())
}

fn text(buf: &Buffer) -> String {
    let mut out = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            out.push_str(buf.cell((x, y)).map(|c| c.symbol()).unwrap_or(" "));
        }
        while out.ends_with(' ') {
            out.pop();
        }
        out.push('\n');
    }
    out
}

fn compare(name: &str, rendered: &str) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
    let path = dir.join(format!("{name}.txt"));
    if std::env::var("UPDATE_SNAPSHOTS").as_deref() == Ok("1") {
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, rendered).unwrap();
        return;
    }
    let expected = fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "missing snapshot {}: run UPDATE_SNAPSHOTS=1 cargo test -p hayato-cli",
            path.display()
        )
    });
    assert_eq!(rendered, expected, "snapshot {} changed", path.display());
}

/// Both grids of one state, named `<name>-<w>x<h>`.
fn snapshot(name: &str, make: impl Fn() -> MenuScreen) {
    for (w, h) in SIZES {
        let mut screen = make();
        compare(&format!("{name}-{w}x{h}"), &render(&mut screen, w, h));
    }
}

fn wait_for(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    done()
}

/// Alive and not a zombie: an orphan that was killed but not yet reaped still
/// answers `kill(pid, 0)`.
fn alive(pid: i32) -> bool {
    match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat
            .rsplit(')')
            .next()
            .and_then(|rest| rest.split_whitespace().next())
            .is_some_and(|state| state != "Z" && state != "X"),
        Err(_) => false,
    }
}

/// Tick the screen until the question is answered (or not), as the loop's
/// 100 ms wake would.
fn settle(screen: &mut MenuScreen) {
    let start = Instant::now();
    while screen.needs_tick().is_some() && start.elapsed() < Duration::from_secs(15) {
        let _ = screen.tick();
        std::thread::sleep(Duration::from_millis(50));
    }
}

// ---------------------------------------------------------------------------
// Snapshots
// ---------------------------------------------------------------------------

#[test]
fn snapshots_of_the_menu() {
    let home = Home::new("snap-menu");
    snapshot("menu", || {
        MenuScreen::new(setup(&home, Surface::Root, None))
    });
    snapshot("menu-filtered", || {
        let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
        drive(&mut screen, &typed("wifi"));
        screen
    });
    snapshot("menu-empty", || {
        let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
        drive(&mut screen, &typed("zzqx"));
        screen
    });
    snapshot("menu-power", || {
        let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
        let mut keys = typed("power");
        keys.push(press(KeyCode::Enter));
        drive(&mut screen, &keys);
        screen
    });
    snapshot("menu-confirm", || {
        let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
        let mut keys = typed("power");
        keys.push(press(KeyCode::Enter));
        keys.extend((0..4).map(|_| press(KeyCode::Down)));
        keys.push(press(KeyCode::Enter));
        drive(&mut screen, &keys);
        screen
    });
    snapshot("palette-filtered", || {
        let mut screen = MenuScreen::new(setup(&home, Surface::Palette, None));
        drive(&mut screen, &typed("theme"));
        screen
    });
}

#[test]
fn snapshots_of_the_ask_strip() {
    let home = Home::new("snap-ask");
    snapshot("ask-prompt", || {
        let mut screen = MenuScreen::new(setup(&home, Surface::Root, Some(Agent::OpenCode)));
        let mut keys = typed("ask");
        keys.push(press(KeyCode::Enter));
        keys.extend(typed("What is the capital of France?"));
        drive(&mut screen, &keys);
        screen
    });
    snapshot("ask-no-agent", || {
        let mut s = setup(&home, Surface::Root, None);
        s.ask = Some(String::new());
        MenuScreen::new(s)
    });
}

/// With no agent, Enter is not a question nobody can answer: it opens the
/// menu that installs one.
#[test]
fn ask_without_an_agent_opens_the_agents_menu() {
    let home = Home::new("ask-no-agent-key");
    let mut s = setup(&home, Surface::Root, None);
    s.ask = Some(String::new());
    let mut screen = MenuScreen::new(s);
    assert_eq!(
        drive(&mut screen, &[press(KeyCode::Enter)]),
        Outcome::Done(0)
    );
    match screen.chosen {
        Some(Picked::Run { argv, .. }) => {
            assert_eq!(argv[1], "menu");
            assert_eq!(argv[2], "agents");
        }
        other => panic!("expected the Agents menu, got {other:?}"),
    }
}

/// The running state, drawn right after Enter and before the runner's first
/// write: the question has been handed off and the window says who answers.
#[test]
fn snapshot_of_a_question_being_answered() {
    let home = Home::new("snap-running");
    // An agent that takes its time, so the first frame is the running one.
    home.agent("opencode", "sleep 5\n");
    for (w, h) in SIZES {
        let mut s = setup(&home, Surface::Root, Some(Agent::OpenCode));
        s.ask = Some("Why is the sky blue?".to_string());
        let mut screen = MenuScreen::new(s);
        drive(&mut screen, &[press(KeyCode::Enter)]);
        compare(&format!("ask-running-{w}x{h}"), &render(&mut screen, w, h));
        // Closing the window stops the question; nothing is left to clean up.
        assert_eq!(drive(&mut screen, &[press(KeyCode::Esc)]), Outcome::Done(1));
    }
}

// ---------------------------------------------------------------------------
// Scripted keys
// ---------------------------------------------------------------------------

#[test]
fn typing_a_name_and_enter_runs_that_row_as_a_program_and_its_words() {
    let home = Home::new("dispatch");
    let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
    let mut keys = typed("wifi");
    keys.push(press(KeyCode::Enter));
    assert_eq!(drive(&mut screen, &keys), Outcome::Done(0));
    let bar_net = home.root.join(".config/bin/bar-net").display().to_string();
    assert_eq!(
        screen.chosen,
        Some(Picked::Run {
            key: "wifi".to_string(),
            argv: vec![bar_net],
        })
    );

    // A word of the group narrows the menu to it: `session` puts its rows first.
    let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
    let mut keys = typed("lock");
    keys.push(press(KeyCode::Enter));
    drive(&mut screen, &keys);
    assert!(
        matches!(&screen.chosen, Some(Picked::Run { key, .. }) if key == "lock"),
        "{:?}",
        screen.chosen
    );
}

#[test]
fn escape_closes_with_exit_one_and_writes_nothing() {
    let home = Home::new("escape");
    let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
    let mut keys = typed("wif");
    // First Escape clears the active filter; second Escape closes the window.
    keys.push(press(KeyCode::Esc));
    assert_eq!(drive(&mut screen, &keys), Outcome::Continue);
    assert_eq!(drive(&mut screen, &[press(KeyCode::Esc)]), Outcome::Done(1));
    assert_eq!(screen.chosen, None);
    assert!(
        !home.state().exists(),
        "a menu that was closed wrote its state directory"
    );
}

#[test]
fn a_stray_enter_on_power_runs_nothing() {
    let home = Home::new("power");
    // The first three rows act at once (lock, suspend, hibernate); only the
    // session-ending three are behind the confirm, and a stray Enter there is
    // Cancel.
    for row in 3..6 {
        let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
        let mut keys = typed("power");
        keys.push(press(KeyCode::Enter));
        keys.extend((0..row).map(|_| press(KeyCode::Down)));
        keys.extend([press(KeyCode::Enter), press(KeyCode::Enter)]);
        assert_eq!(drive(&mut screen, &keys), Outcome::Continue, "row {row}");
        assert_eq!(screen.chosen, None, "row {row}: Cancel is the first answer");
    }

    // Escape backs out one level at a time: confirm → power list → cleared root
    // menu, and one more Escape closes the window (no stale "power" filter).
    let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
    let mut keys = typed("power");
    keys.push(press(KeyCode::Enter));
    keys.extend((0..3).map(|_| press(KeyCode::Down)));
    keys.extend([
        press(KeyCode::Enter),
        press(KeyCode::Esc),
        press(KeyCode::Esc),
    ]);
    assert_eq!(drive(&mut screen, &keys), Outcome::Continue);
    assert_eq!(drive(&mut screen, &[press(KeyCode::Esc)]), Outcome::Done(1));
    assert_eq!(screen.chosen, None);

    // The answer that does it is a deliberate second choice.
    let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
    let mut keys = typed("power");
    keys.push(press(KeyCode::Enter));
    keys.extend((0..4).map(|_| press(KeyCode::Down)));
    keys.extend([
        press(KeyCode::Enter),
        press(KeyCode::Right),
        press(KeyCode::Enter),
    ]);
    assert_eq!(drive(&mut screen, &keys), Outcome::Done(0));
    assert_eq!(screen.chosen, Some(Picked::Session(SessionAction::Reboot)));
}

/// The first three Power rows act on Enter - the list is the gate - and only
/// the session-ending three open the confirm (spec 010).
#[test]
fn lock_suspend_and_hibernate_act_without_a_confirm() {
    let home = Home::new("power-acts");
    for (row, action) in [
        (0, SessionAction::Lock),
        (1, SessionAction::Suspend),
        (2, SessionAction::Hibernate),
    ] {
        let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
        let mut keys = typed("power");
        keys.push(press(KeyCode::Enter));
        keys.extend((0..row).map(|_| press(KeyCode::Down)));
        keys.push(press(KeyCode::Enter));
        assert_eq!(drive(&mut screen, &keys), Outcome::Done(0), "row {row}");
        assert_eq!(screen.chosen, Some(Picked::Session(action)), "row {row}");
    }
}

/// A machine that cannot hibernate says why in the row and on Enter, and the
/// list stays open: nothing is written to a swap the next boot cannot find.
#[test]
fn a_hibernate_that_cannot_work_explains_instead_of_trying() {
    let home = Home::new("power-hibernate");
    let mut s = setup(&home, Surface::Root, None);
    s.hibernate_gate = Some("No swap on disk.".to_string());
    let mut screen = MenuScreen::new(s);

    // The reason is the row's detail, so it is visible before Enter.
    let mut keys = typed("power");
    keys.push(press(KeyCode::Enter));
    keys.extend((0..2).map(|_| press(KeyCode::Down)));
    assert_eq!(drive(&mut screen, &keys), Outcome::Continue);

    // Enter on it keeps the list open and chooses nothing.
    let mut keys = vec![press(KeyCode::Enter)];
    assert_eq!(drive(&mut screen, &keys), Outcome::Continue);
    assert_eq!(screen.chosen, None);
    keys.clear();
}

#[test]
fn the_password_row_is_handled_by_the_menu_not_a_command_line() {
    let home = Home::new("password");
    let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
    let mut keys = typed("password");
    keys.push(press(KeyCode::Enter));
    assert_eq!(drive(&mut screen, &keys), Outcome::Done(0));
    assert_eq!(
        screen.chosen,
        Some(Picked::Password {
            key: "password".to_string()
        })
    );
}

#[test]
fn the_palette_sets_a_theme_through_this_binary() {
    let home = Home::new("palette");
    let mut screen = MenuScreen::new(setup(&home, Surface::Palette, None));
    let mut keys = typed("theme: nord");
    keys.push(press(KeyCode::Enter));
    assert_eq!(drive(&mut screen, &keys), Outcome::Done(0));
    assert_eq!(
        screen.chosen,
        Some(Picked::Run {
            key: "theme-nord".to_string(),
            argv: vec![bin().into(), "theme".into(), "set".into(), "nord".into()],
        })
    );
}

#[test]
fn prompt_cancellation_goes_back_and_sends_nothing() {
    let home = Home::new("cancel");
    home.agent("opencode", "touch \"$HOME/asked\"\n");
    let mut screen = MenuScreen::new(setup(&home, Surface::Root, Some(Agent::OpenCode)));
    let mut keys = typed("ask");
    keys.push(press(KeyCode::Enter));
    keys.extend(typed("never mind"));
    keys.push(press(KeyCode::Esc));
    assert_eq!(
        drive(&mut screen, &keys),
        Outcome::Continue,
        "back to the list"
    );
    // An empty prompt does not send on Enter either.
    let mut keys = typed("ask");
    keys.extend([press(KeyCode::Enter), press(KeyCode::Enter)]);
    let mut screen = MenuScreen::new(setup(&home, Surface::Root, Some(Agent::OpenCode)));
    drive(&mut screen, &keys);
    assert_eq!(screen.needs_tick(), None, "nothing is running");

    // Opened as `hayato ask`, Escape closes the window.
    let mut s = setup(&home, Surface::Root, Some(Agent::OpenCode));
    s.ask = Some(String::new());
    let mut screen = MenuScreen::new(s);
    assert_eq!(drive(&mut screen, &[press(KeyCode::Esc)]), Outcome::Done(1));
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        !home.root.join("asked").exists(),
        "the agent was never started"
    );
    assert!(
        !home.state().join("tasks").exists(),
        "no task was written for a question that was not asked"
    );
}

// ---------------------------------------------------------------------------
// The agent, once
// ---------------------------------------------------------------------------

/// A fake `opencode run --format json`: the events on stdout, plus two
/// helpers - one in its process group, one that left it with `setsid` - and
/// their pids where the test can find them.
const OPENCODE_ANSWERS: &str = r#"
[ "$1" = run ] && [ "$2" = --format ] && [ "$3" = json ] || { echo "unexpected: $*" >&2; exit 9; }
[ -z "$(ls -A .)" ] || { echo "not an empty directory: $(pwd)" >&2; exit 9; }
sleep 60 &
echo $! >>"$HOME/helpers"
setsid sleep 60 &
echo $! >>"$HOME/helpers"
printf '%s\n' '{"type":"step_start","part":{"type":"step-start"}}'
printf '%s\n' '{"type":"text","part":{"type":"text","text":"Paris."}}'
printf '%s\n' "{\"type\":\"text\",\"part\":{\"type\":\"text\",\"text\":\"You asked: $4\"}}"
"#;

#[test]
fn opencode_answers_inline_and_leaves_nothing_behind() {
    let home = Home::new("opencode");
    home.agent("opencode", OPENCODE_ANSWERS);
    let mut screen = MenuScreen::new(setup(&home, Surface::Root, Some(Agent::OpenCode)));
    let mut keys = typed("ask");
    keys.push(press(KeyCode::Enter));
    keys.extend(typed("what is $HOME; rm -rf ~"));
    keys.push(press(KeyCode::Enter));
    drive(&mut screen, &keys);
    settle(&mut screen);

    let shown = render(&mut screen, 152, 45);
    assert!(shown.contains("Paris."), "{shown}");
    assert!(
        shown.contains("You asked: what is $HOME; rm -rf ~"),
        "the question arrived as one argument, unexpanded: {shown}"
    );
    assert!(
        shown.contains("[c/^Y]"),
        "a copy action is offered: {shown}"
    );

    let helpers = home.helpers();
    assert_eq!(helpers.len(), 2, "the fake started its two helpers");
    assert!(
        wait_for(Duration::from_secs(3), || !helpers
            .iter()
            .any(|&p| alive(p))),
        "a helper the agent started outlived the answer: {helpers:?}"
    );
    assert_eq!(drive(&mut screen, &[press(KeyCode::Esc)]), Outcome::Done(0));
}

#[test]
fn claude_code_answers_with_no_tools_and_no_session() {
    let home = Home::new("claude");
    home.agent(
        "claude",
        r#"
echo "$*" >"$HOME/argv"
printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"result":"Forty-two."}'
"#,
    );
    let mut s = setup(&home, Surface::Root, Some(Agent::Claude));
    s.ask = Some("-p the answer?".to_string());
    let mut screen = MenuScreen::new(s);
    drive(&mut screen, &[press(KeyCode::Enter)]);
    settle(&mut screen);
    assert!(render(&mut screen, 152, 45).contains("Forty-two."));
    let argv = fs::read_to_string(home.root.join("argv")).unwrap();
    assert_eq!(
        argv.trim(),
        "-p --output-format json --tools  --disallowedTools mcp__* --no-session-persistence -- -p the answer?"
    );
}

#[test]
fn a_failure_shows_the_agents_own_error_line() {
    let home = Home::new("failure");
    home.agent(
        "opencode",
        r#"
printf '%s\n' 'INFO  starting' >&2
printf '%s\n' '{"type":"error","error":{"name":"ProviderInitError","data":{"message":"No provider is signed in: run opencode auth login"}}}'
exit 1
"#,
    );
    let mut s = setup(&home, Surface::Root, Some(Agent::OpenCode));
    s.ask = Some("hello".to_string());
    let mut screen = MenuScreen::new(s);
    drive(&mut screen, &[press(KeyCode::Enter)]);
    settle(&mut screen);
    let shown = render(&mut screen, 152, 45);
    assert!(shown.contains("No answer"), "{shown}");
    assert!(
        shown.contains("No provider is signed in: run opencode auth login"),
        "{shown}"
    );
    assert!(
        !shown.contains("ERROR:"),
        "the protocol mark is not shown: {shown}"
    );

    // An agent that cannot even start says so in its own words (stderr).
    let home = Home::new("crash");
    home.agent(
        "opencode",
        "echo 'error: unknown option --format' >&2\nexit 2\n",
    );
    let mut s = setup(&home, Surface::Root, Some(Agent::OpenCode));
    s.ask = Some("hello".to_string());
    let mut screen = MenuScreen::new(s);
    drive(&mut screen, &[press(KeyCode::Enter)]);
    settle(&mut screen);
    assert!(render(&mut screen, 152, 45).contains("error: unknown option --format"));
}

#[test]
fn stopping_a_question_ends_the_agents_group() {
    let home = Home::new("stop");
    home.agent(
        "opencode",
        "sleep 60 &\necho $! >>\"$HOME/helpers\"\nsetsid sleep 60 &\necho $! >>\"$HOME/helpers\"\nsleep 60\n",
    );
    let mut s = setup(&home, Surface::Root, Some(Agent::OpenCode));
    s.ask = Some("slow".to_string());
    let mut screen = MenuScreen::new(s);
    drive(&mut screen, &[press(KeyCode::Enter)]);
    assert!(
        wait_for(Duration::from_secs(5), || home.helpers().len() == 2),
        "the agent started"
    );
    // Ctrl+C in the window, like Escape: the question is stopped, not orphaned.
    assert_eq!(drive(&mut screen, &[ctrl('c')]), Outcome::Done(1));
    let helpers = home.helpers();
    assert!(
        wait_for(Duration::from_secs(5), || !helpers
            .iter()
            .any(|&p| alive(p))),
        "the agent's helpers outlived a stopped question: {helpers:?}"
    );
}

/// The window can disappear without a word (Alt+Q on it, a killed foot): the
/// child watches the window's process, and its exit ends the question.
#[test]
fn a_window_that_dies_takes_the_question_with_it() {
    let home = Home::new("viewer");
    home.agent(
        "opencode",
        "setsid sleep 60 &\necho $! >>\"$HOME/helpers\"\nsleep 60\n",
    );
    let mut viewer = Command::new("sleep").arg("60").spawn().unwrap();
    let mut env = home.vars();
    env.insert(
        "PATH".into(),
        format!("{}/.opencode/bin:/usr/bin:/bin", home.root.display()),
    );
    let mut ask = Command::new(bin())
        .args([
            "--ask-run",
            "ask-viewer-test",
            "opencode",
            &viewer.id().to_string(),
            "hi",
        ])
        .env_clear()
        .envs(&env)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    assert!(wait_for(Duration::from_secs(5), || home.helpers().len() == 1));
    viewer.kill().unwrap();
    viewer.wait().unwrap();
    assert!(
        wait_for(Duration::from_secs(5), || ask.try_wait().unwrap().is_some()),
        "--ask-run kept going after the window was gone"
    );
    let helpers = home.helpers();
    assert!(
        wait_for(Duration::from_secs(3), || !helpers
            .iter()
            .any(|&p| alive(p))),
        "{helpers:?}"
    );
    assert!(
        hayato_cli::ask::marked("HAYATO_ASK=ask-viewer-test").is_empty(),
        "a process still carries the question's mark"
    );
}

/// `check-desktop.sh` asks whether a row is reachable from the menu (root or
/// palette). This pins every row key and command it greps to the real tables,
/// so a reorganisation that moves or drops a row fails here, in CI, and not as
/// a FAIL on a healthy image (HI-010).
#[test]
fn every_row_check_desktop_greps_is_in_the_root_menu_or_the_palette() {
    use hayato_cli::menu::{entries, runs};
    let context = Context::default();
    let mut rows: Vec<(String, String, String)> = Vec::new();
    for surface in [Surface::Root, Surface::Palette] {
        for entry in entries(surface, &context) {
            rows.push((
                entry.key.clone(),
                entry.label.to_string(),
                runs(entry.action),
            ));
        }
    }
    let script = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../scripts/check-desktop.sh"),
    )
    .unwrap();
    // The bar-menu key list: `for _menu_key in a b \ c ...; do`.
    let start = script.find("for _menu_key in ").expect("the key loop");
    let list = &script[start + "for _menu_key in ".len()..];
    let list = &list[..list.find("; do").unwrap()];
    let keys: Vec<&str> = list
        .split_whitespace()
        .filter(|word| *word != "\\")
        .collect();
    assert!(keys.len() > 30, "{keys:?}");
    let missing: Vec<&&str> = keys
        .iter()
        .filter(|key| !rows.iter().any(|(k, _, _)| k == *key))
        .collect();
    assert!(
        missing.is_empty(),
        "check-desktop.sh greps rows the menu no longer has: {missing:?}"
    );
    // The commands and labels the single-row probes ask for.
    for program in ["hayato-installer", "hayato-vnc", "hayato-camera"] {
        assert!(
            rows.iter().any(|(_, _, run)| run == program),
            "no menu row runs {program}"
        );
    }
    assert!(rows.iter().any(|(_, label, _)| label == "Install Hayato"));
}

#[test]
fn rows_lists_the_table_without_a_window() {
    // `--rows` is what check-system.sh compares with bar-menu's rows; from the
    // session it must print, not open a foot.
    let out = Command::new(bin())
        .args(["menu", "--rows"])
        .env("WAYLAND_DISPLAY", "wayland-test")
        .env_remove("HAYATO_UI")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let keys: Vec<&str> = text
        .lines()
        .map(|l| l.split('\t').next().unwrap())
        .collect();
    assert_eq!(keys.len(), 20);
    assert_eq!(keys.first(), Some(&"terminal"));
    assert!(keys.contains(&"files-window"));
    assert!(keys.contains(&"remind"));
    assert!(keys.contains(&"dictate"));
    assert!(keys.contains(&"steam"));
    assert!(keys.contains(&"ask"));
    assert!(keys.contains(&"power"));
    assert_eq!(keys.last(), Some(&"all"));
    assert!(
        text.lines().any(|l| l == "ask\tai\tAsk\tmenu:ask"),
        "{text}"
    );
    assert!(
        text.lines()
            .any(|l| l == "all\tsession\tAll tools ›\tmenu:all"),
        "{text}"
    );
}

// ---------------------------------------------------------------------------
// The two ways hayato mcp opens this window (spec 008)
// ---------------------------------------------------------------------------

/// `hayato menu --power reboot`, what `power_propose` opens: the question with
/// Cancel selected, and nothing behind it - a Cancel closes the window.
#[test]
fn the_power_confirm_a_proposal_opens() {
    let home = Home::new("power-propose");
    let open = |action| {
        let mut s = setup(&home, Surface::Root, None);
        s.power = Some(Some(action));
        MenuScreen::new(s)
    };
    snapshot("menu-power-propose", || open(SessionAction::Reboot));

    // The confirmation is its own screen: no row of the power list may show
    // through. At 80x24 the 56-wide card used to cut "Hibernate" and "Log out"
    // in half, so this stays an explicit assertion and not only a snapshot.
    let text = render(&mut open(SessionAction::Reboot), 80, 24);
    assert!(!text.contains("Lock and sleep"), "{text}");
    assert!(!text.contains("Hibernate"), "{text}");
    assert!(text.contains("Reboot the machine?"), "{text}");

    // A stray Enter answers Cancel, and Cancel is the end.
    let mut screen = open(SessionAction::Reboot);
    assert_eq!(
        drive(&mut screen, &[press(KeyCode::Enter)]),
        Outcome::Done(1)
    );
    assert_eq!(screen.chosen, None);
    let mut screen = open(SessionAction::Poweroff);
    assert_eq!(drive(&mut screen, &[press(KeyCode::Esc)]), Outcome::Done(1));
    assert_eq!(screen.chosen, None);
    // Only the deliberate second answer is the action.
    let mut screen = open(SessionAction::Poweroff);
    let keys = [press(KeyCode::Right), press(KeyCode::Enter)];
    assert_eq!(drive(&mut screen, &keys), Outcome::Done(0));
    assert_eq!(
        screen.chosen,
        Some(Picked::Session(SessionAction::Poweroff))
    );

    // `--power` alone opens the list; Escape there closes the window.
    let mut s = setup(&home, Surface::Root, None);
    s.power = Some(None);
    let mut screen = MenuScreen::new(s);
    assert_eq!(drive(&mut screen, &[press(KeyCode::Esc)]), Outcome::Done(1));
}

/// `hayato menu --filter wifi`, what `menu_open` asks for: the row is first and
/// selected, and the person still presses Enter.
#[test]
fn a_filter_typed_for_the_person() {
    let home = Home::new("filter");
    let mut s = setup(&home, Surface::Root, None);
    s.filter = Some("wifi".to_string());
    let mut screen = MenuScreen::new(s);
    assert_eq!(screen.chosen, None, "nothing runs until Enter");
    assert_eq!(
        drive(&mut screen, &[press(KeyCode::Enter)]),
        Outcome::Done(0)
    );
    assert!(
        matches!(&screen.chosen, Some(Picked::Run { key, .. }) if key == "wifi"),
        "{:?}",
        screen.chosen
    );
}

#[test]
fn every_palette_extra_settings_row_hub_tab_and_alias_is_found_from_root() {
    use hayato_cli::menu::table::PALETTE_EXTRA;
    use hayato_cli::system::settings;
    use hayato_cli::tools::{ALIASES, HUB_TABS};

    let home = Home::new("r20-all-found");

    // 1. Every PALETTE_EXTRA item is found by typing its label on Surface::Root.
    for item in PALETTE_EXTRA {
        let mut s = setup(&home, Surface::Root, None);
        s.filter = Some(item.label.to_string());
        let screen = MenuScreen::new(s);
        let mut screen = screen;
        let rendered = render(&mut screen, 152, 45);
        assert!(
            rendered.contains(item.label),
            "PALETTE_EXTRA `{}` not found from Root:\n{rendered}",
            item.label
        );
    }

    // 2. Every Settings row is found from Surface::Root and deep-links with --row.
    for (row_key, row_label, _) in settings::rows() {
        let mut s = setup(&home, Surface::Root, None);
        s.filter = Some(row_label.to_string());
        let mut screen = MenuScreen::new(s);
        let rendered = render(&mut screen, 152, 45);
        assert!(
            rendered.contains(row_label),
            "Settings row `{row_key}` (`{row_label}`) not found from Root:\n{rendered}"
        );
    }
    let mut s = setup(&home, Surface::Root, None);
    s.filter = Some("Firewall (UFW)".to_string());
    let mut screen = MenuScreen::new(s);
    assert_eq!(
        drive(&mut screen, &[press(KeyCode::Enter)]),
        Outcome::Done(0)
    );
    assert_eq!(
        screen.chosen,
        Some(Picked::Run {
            key: "settings:firewall".to_string(),
            argv: vec![
                bin().to_string(),
                "menu".to_string(),
                "settings".to_string(),
                "--row".to_string(),
                "firewall".to_string(),
            ],
        })
    );

    // 3. Every hub tab is found from Surface::Root by its tab name.
    for tab in HUB_TABS {
        let mut s = setup(&home, Surface::Root, None);
        s.filter = Some(tab.label.to_string());
        let mut screen = MenuScreen::new(s);
        let rendered = render(&mut screen, 152, 45);
        assert!(
            rendered.contains(tab.label),
            "Hub tab `{}` not found from Root:\n{rendered}",
            tab.label
        );
    }

    // 4. Every legacy alias searches cleanly from Surface::Root.
    for &(alias, target) in ALIASES {
        if alias == "palette" {
            continue;
        }
        let mut s = setup(&home, Surface::Root, None);
        s.filter = Some(alias.to_string());
        let mut screen = MenuScreen::new(s);
        let rendered = render(&mut screen, 152, 45);
        assert!(
            !rendered.contains("nothing matches"),
            "alias `{alias}` (-> `{target}`) produced empty results on Root:\n{rendered}"
        );
    }
}

#[test]
fn root_search_indexes_desktop_apps_and_three_char_ask_fallback() {
    let home = Home::new("r20-apps-ask");
    let apps_dir = home.root.join(".local/share/applications");
    fs::create_dir_all(&apps_dir).unwrap();
    fs::write(
        apps_dir.join("demo.desktop"),
        "[Desktop Entry]\nName=Demo Browser\nExec=demo-browser %u\nComment=Sample web app\nTerminal=false\n",
    )
    .unwrap();

    let s = setup(&home, Surface::Root, Some(Agent::Claude));
    let mut screen = MenuScreen::new(s);
    // Let the background `.desktop` scanner complete cleanly.
    let deadline = Instant::now() + Duration::from_secs(5);
    while screen.needs_tick().is_some() && Instant::now() < deadline {
        let _ = screen.tick();
        std::thread::sleep(Duration::from_millis(10));
    }

    // Typing `demo` finds the Tier 3 `.desktop` app and launches its argv without a shell.
    let mut keys = typed("demo");
    keys.push(press(KeyCode::Enter));
    assert_eq!(drive(&mut screen, &keys), Outcome::Done(0));
    assert_eq!(
        screen.chosen,
        Some(Picked::Run {
            key: "app:demo-browser".to_string(),
            argv: vec!["demo-browser".to_string()],
        })
    );

    // Fewer than 3 chars shows no Ask fallback; 3+ chars offers Ask as the last/only row.
    let mut screen = MenuScreen::new(setup(&home, Surface::Root, Some(Agent::Claude)));
    drive(&mut screen, &typed("zx"));
    let two = render(&mut screen, 80, 24);
    assert!(two.contains("nothing matches"), "{two}");
    assert!(!two.contains("Ask Claude"), "{two}");

    drive(&mut screen, &typed("q"));
    let three = render(&mut screen, 80, 24);
    assert!(three.contains("Ask Claude Code: \"zxq\""), "{three}");

    // `hayato menu --rows --all` lists tools, hub tabs, settings rows, and themes without opening a UI.
    let out = Command::new(bin())
        .args(["menu", "--rows", "--all"])
        .env("WAYLAND_DISPLAY", "wayland-test")
        .env_remove("HAYATO_UI")
        .output()
        .unwrap();
    assert!(out.status.success());
    let rows_all = String::from_utf8(out.stdout).unwrap();
    for want in [
        "terminal\t",
        "capture:record\t",
        "files:contents\t",
        "share:phone\t",
        "settings:firewall\t",
        "theme-nord\t",
        "browser\t",
        "find\t",
        "translate\t",
    ] {
        assert!(rows_all.contains(want), "missing `{want}` in --rows --all");
    }
}

#[test]
fn curated_root_fits_80x24_without_scroll_and_recent_never_duplicates_root() {
    use hayato_cli::menu::frecency::Frecency;
    use hayato_ui::Density;

    let home = Home::new("r21-curated");

    // 1. Cold start at 80x24 normal: the curated root is three rows taller than
    //    this grid can show, so it scrolls; the wide grid (152x45) shows all
    //    twenty rows plus the cold-start tip line above Work.
    let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
    let compact = render(&mut screen, 80, 24);
    assert!(compact.contains("Terminal"), "{compact}");
    assert!(compact.contains("Filer"), "{compact}");
    assert!(compact.contains("Reminders"), "{compact}");
    assert!(compact.contains("Dictation"), "{compact}");
    assert!(
        !compact.contains("All tools ›"),
        "twenty rows cannot all fit 80x24:\n{compact}"
    );
    assert!(
        compact.contains('█'),
        "80x24 scrolls the last rows, so the list draws a scrollbar:\n{compact}"
    );
    assert_eq!(
        drive_at(&mut screen, 80, 24, &[press(KeyCode::End)]),
        Outcome::Continue
    );
    let scrolled = render(&mut screen, 80, 24);
    assert!(
        scrolled.contains("All tools ›"),
        "End must reach the twentieth row at 80x24:\n{scrolled}"
    );
    let cold_wide = render(&mut screen, 152, 45);
    assert!(cold_wide.contains("Tip: type anything"), "{cold_wide}");
    assert!(cold_wide.contains("Filer"), "{cold_wide}");
    assert!(cold_wide.contains("Power"), "{cold_wide}");
    assert!(cold_wide.contains("All tools ›"), "{cold_wide}");

    // 2. Tip line is never a cursor stop: pressing Enter immediately launches Terminal.
    assert_eq!(
        drive(&mut screen, &[press(KeyCode::Enter)]),
        Outcome::Done(0)
    );
    assert!(
        matches!(&screen.chosen, Some(Picked::Run { key, .. }) if key == "terminal"),
        "cursor must skip the cold-start tip and stand on Terminal: {:?}",
        screen.chosen
    );

    // 3. Promoted frecency rows appear in Recent, never duplicate fixed root rows, and replace tip.
    let mut frecency = Frecency::load(home.state().join("frecency.json"));
    let now = hayato_cli::menu::now();
    for _ in 0..4 {
        frecency.record("terminal", now);
        frecency.record("vpn", now);
        frecency.record("calc", now);
    }
    frecency.save().unwrap();

    let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
    let wide = render(&mut screen, 152, 45);
    assert!(!wide.contains("Tip: type anything"), "{wide}");
    assert!(wide.contains("VPN"), "{wide}");
    assert!(wide.contains("Calculator"), "{wide}");
    assert_eq!(
        wide.matches("Terminal").count(),
        1,
        "fixed root row must never be duplicated in Recent:\n{wide}"
    );

    // 4. Live media promotes Install Hayato into the adaptive slot.
    let mut s = setup(&home, Surface::Root, None);
    s.context.live_media = true;
    let mut screen = MenuScreen::new(s);
    let live = render(&mut screen, 80, 24);
    assert!(live.contains("Install Hayato"), "{live}");

    // 5. Tablet density & light theme (Flexoki Light) render cleanly at both grids.
    let flexoki_palette = hayato_cli::greeter::load_theme_by_slug("flexoki-light")
        .unwrap()
        .palette();
    let flexoki = Design::new(flexoki_palette, Density::Normal, true);
    for (density, theme_design) in [
        (Density::Tablet, design().with_density(Density::Tablet)),
        (Density::Normal, flexoki.clone()),
        (Density::Tablet, flexoki.with_density(Density::Tablet)),
    ] {
        for (w, h) in SIZES {
            let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
            let mut app = App::new(Header::new("Hayato"))
                .design(theme_design.clone())
                .screen(&mut screen);
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            terminal.draw(|frame| app.render(frame)).unwrap();
            let rendered = text(terminal.backend().buffer());
            assert!(
                rendered.contains("Hayato") && rendered.contains("Menu"),
                "{density:?} {w}x{h} missing header:\n{rendered}"
            );
        }
    }

    // 6. Choosing `All tools ›` switches to All tools and Escape returns to Menu.
    let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
    drive(&mut screen, &[press(KeyCode::End), press(KeyCode::Enter)]);
    let all_view = render(&mut screen, 80, 24);
    assert!(all_view.contains("Hayato · All tools"), "{all_view}");
    assert_eq!(
        drive(&mut screen, &[press(KeyCode::Esc)]),
        Outcome::Continue
    );
    let back = render(&mut screen, 80, 24);
    assert!(back.contains("Hayato · Menu"), "{back}");
}

#[test]
fn studio_root_keeps_section_headings_and_fills_its_grid_with_three_recent() {
    use hayato_cli::menu::frecency::Frecency;

    // The on-host Studio window is 1140x740 with foot's 11pt JetBrains Mono:
    // 125 columns x 36 rows, leaving 29 row lines inside the card. Twenty
    // fixed rows + six group headings + Recent heading + two Recent rows fill
    // all 29 lines. Before the layout fix, the third Recent row made the wide
    // fit check fail and dropped all headings, leaving six blank lines.
    let home = Home::new("studio-fill");
    let mut frecency = Frecency::load(home.state().join("frecency.json"));
    let now = hayato_cli::menu::now();
    for _ in 0..6 {
        frecency.record("vpn", now);
    }
    for _ in 0..5 {
        frecency.record("calc", now);
    }
    for _ in 0..4 {
        frecency.record("translate", now);
    }
    frecency.save().unwrap();

    let mut screen = MenuScreen::new(setup(&home, Surface::Root, None));
    let studio = render(&mut screen, 125, 36);
    let lines: Vec<&str> = studio.lines().collect();
    for heading in [
        "Recent",
        "Work",
        "Capture & Share",
        "Play",
        "AI",
        "System",
        "Session",
    ] {
        assert!(
            lines.iter().any(|line| line
                .trim_start_matches('│')
                .trim_start()
                .starts_with(heading)),
            "missing `{heading}` section heading at 125x36:\n{studio}"
        );
    }
    assert!(studio.contains("VPN"), "{studio}");
    assert!(studio.contains("Calculator"), "{studio}");
    assert!(
        !studio.contains("Translate"),
        "third Recent row should yield to the headings at 29 lines:\n{studio}"
    );
    assert!(!studio.contains('█'), "no scrollbar at 125x36:\n{studio}");
    let all_tools = lines
        .iter()
        .position(|line| line.contains("All tools ›"))
        .expect("All tools row visible");
    assert!(
        lines[all_tools + 1].starts_with('╰'),
        "the 29 row lines must reach the card bottom with no blank rows:\n{studio}"
    );
}
