//! Live-Recording Quick Control HUD (`LiveHudScreen`, `hayato studio --hud`).
//!
//! Triggered by left-clicking the minimal Waybar REC icon (or pressing
//! `Alt+Ctrl+R` while recording). Gives instant live controls without
//! interrupting the recording:
//! - Live PipeWire audio switching & mixing (`Off` / `Mic` / `System` / `Both`).
//! - Animated 60 FPS webcam PiP corner gliding (`TL` / `TR` / `BL` / `BR` / `CTR`)
//!   + size (`S`/`M`/`L`), Hide/Show, Sticky across workspaces, and Mirror toggle.
//! - Active fullscreen window warning + 1-key `[u] Unfullscreen`.
//! - `[Space] Stop Recording` or `[Esc] Hide HUD`.

use std::time::Duration;

use hayato_ui::recording::{self, AudioMode, PipCorner, PipSize, StudioSession};
use hayato_ui::widgets::{put, put_trunc};
use hayato_ui::{
    BodyCtx, ColorRole, Design, Header, KeyHint, Outcome, Screen, TextStyle, draw_badge, draw_card,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use super::digits::draw_pixel_digits;
use super::{format_bytes, format_elapsed, now_epoch, sway_ipc};

pub struct LiveHudScreen {
    session: StudioSession,
    elapsed_str: String,
    size_str: String,
    fullscreen_active: bool,
    status_note: String,
    header: Header,
    keybar: Vec<KeyHint>,
    pulse_on: bool,
    reduced_motion: bool,
    hits: Vec<(Rect, usize)>,
}

impl LiveHudScreen {
    pub fn new(session: StudioSession) -> Self {
        let mut s = Self {
            session,
            elapsed_str: "00:00:00".to_string(),
            size_str: "0 B".to_string(),
            fullscreen_active: false,
            status_note: "Live controls · Esc hides HUD without stopping".to_string(),
            header: Header::new("Hayato").subtitle("REC LIVE"),
            keybar: vec![
                KeyHint::new("1-4", "audio"),
                KeyHint::new("v", "cam"),
                KeyHint::new("c", "corner"),
                KeyHint::new("s", "sticky"),
                KeyHint::new("Space", "stop"),
                KeyHint::new("Esc", "hide"),
            ],
            pulse_on: true,
            reduced_motion: false,
            hits: Vec::with_capacity(12),
        };
        s.refresh_telemetry();
        s
    }

    fn apply_action(&mut self, id: usize, reduced: bool) -> Outcome {
        match id {
            10 => {
                super::set_audio_live(AudioMode::Off);
                self.session.audio = AudioMode::Off;
                self.status_note = "Audio muted (live)".to_string();
            }
            11 => {
                super::set_audio_live(AudioMode::Mic);
                self.session.audio = AudioMode::Mic;
                self.status_note = "Audio switched to Mic (live)".to_string();
            }
            12 => {
                super::set_audio_live(AudioMode::System);
                self.session.audio = AudioMode::System;
                self.status_note = "Audio switched to System line-out (live)".to_string();
            }
            13 => {
                super::set_audio_live(AudioMode::Both);
                self.session.audio = AudioMode::Both;
                self.status_note = "Audio mixed: Mic + System (live)".to_string();
            }
            20 => {
                super::toggle_pip_visible(reduced);
                self.refresh_telemetry();
                self.status_note = if self.session.cam_visible {
                    "Webcam PiP shown".to_string()
                } else {
                    "Webcam PiP hidden (stream kept warm)".to_string()
                };
            }
            21 => {
                super::toggle_pip_sticky();
                self.refresh_telemetry();
                self.status_note = if self.session.cam_sticky {
                    "Webcam pinned across all workspaces".to_string()
                } else {
                    "Webcam kept on current workspace".to_string()
                };
            }
            22 => {
                super::toggle_pip_mirror();
                self.refresh_telemetry();
                self.status_note = "Toggled webcam mirror".to_string();
            }
            23 => {
                let next = self.session.cam_size.cycle();
                self.session.cam_size = next;
                super::move_pip_live(self.session.cam_corner, next, reduced);
                self.status_note = format!("Resized webcam to {}", next.as_str().to_uppercase());
            }
            24 => {
                let next = self.session.cam_corner.cycle();
                self.session.cam_corner = next;
                super::move_pip_live(next, self.session.cam_size, reduced);
                self.status_note = format!("Glided webcam to {}", next.short());
            }
            30 => {
                sway_ipc::unfullscreen_active();
                self.fullscreen_active = false;
                self.status_note = "Exited fullscreen so PiP stays on top".to_string();
            }
            _ => return Outcome::Continue,
        }
        Outcome::Consumed
    }

    #[cfg(test)]
    pub fn for_test() -> Self {
        use hayato_ui::recording::QualityPreset;
        use std::path::PathBuf;
        Self::new(StudioSession {
            kind: "screen".to_string(),
            pid: 99999,
            comm: "wf-recorder".to_string(),
            file: PathBuf::from("/home/brunux/Videos/hayato-screen-test.mp4"),
            started_epoch: now_epoch().saturating_sub(252),
            quality: QualityPreset::Balanced,
            audio: AudioMode::Both,
            geometry: None,
            cam_pid: Some(99998),
            cam_visible: true,
            cam_sticky: true,
            cam_corner: PipCorner::BottomRight,
            cam_size: PipSize::Medium,
            cam_mirror: true,
        })
    }

    fn refresh_telemetry(&mut self) {
        if let Some(live) = recording::read_studio_session() {
            self.session = live;
        }
        let secs = now_epoch().saturating_sub(self.session.started_epoch);
        self.elapsed_str = format_elapsed(secs);
        self.size_str = self
            .session
            .file
            .metadata()
            .map(|m| format_bytes(m.len()))
            .unwrap_or_else(|_| "0 B".to_string());
        self.fullscreen_active = sway_ipc::has_active_fullscreen();
        self.header = Header::new("Hayato")
            .subtitle("REC LIVE")
            .status(format!("{} · {}", self.elapsed_str, self.size_str));
    }

    fn draw_mini_monitor(&self, ctx: &mut BodyCtx, x: u16, y: u16) {
        let border_st = ctx.design.style(TextStyle::Dim);
        let cam_st = if self.session.cam_visible {
            Style::default()
                .fg(ctx.design.color(ColorRole::Bg))
                .bg(ctx.design.color(ColorRole::Accent))
                .add_modifier(Modifier::BOLD)
        } else {
            ctx.design.style(TextStyle::Dim)
        };
        let _ = put(ctx.buf, x, y, "╭────────────────╮", 18, border_st);
        for row in 1..=4 {
            let _ = put(ctx.buf, x, y + row, "│                │", 18, border_st);
        }
        let _ = put(ctx.buf, x, y + 5, "╰────────────────╯", 18, border_st);

        let (cx, cy) = match self.session.cam_corner {
            PipCorner::TopLeft => (x + 2, y + 1),
            PipCorner::TopRight => (x + 11, y + 1),
            PipCorner::BottomLeft => (x + 2, y + 4),
            PipCorner::BottomRight => (x + 11, y + 4),
            PipCorner::Center => (x + 6, y + 2),
        };
        let label = if self.session.cam_visible {
            " CAM "
        } else {
            " OFF "
        };
        let _ = put(ctx.buf, cx, cy, label, 5, cam_st);
    }
}

impl Screen for LiveHudScreen {
    fn desired_size(&self) -> Option<(u16, u16)> {
        Some((580, 390))
    }

    fn phase(&self) -> Option<&'static str> {
        Some("studio.hud")
    }

    fn needs_tick(&self) -> Option<Duration> {
        Some(Duration::from_millis(500))
    }

    fn tick(&mut self) -> Outcome {
        self.pulse_on = !self.pulse_on;
        self.refresh_telemetry();
        Outcome::Continue
    }

    fn draw(&mut self, ctx: &mut BodyCtx) {
        self.hits.clear();
        self.reduced_motion = ctx.design.reduced_motion();
        let inner = draw_card(ctx.buf, ctx.area, ctx.design, Some("Live recording"), true);
        if inner.width < 30 || inner.height < 12 {
            return;
        }

        // Row 0..2: Pulsing REC badge + big 3-row pixel timer + mode/size
        let dot_role = if self.pulse_on || ctx.design.reduced_motion() {
            ColorRole::Danger
        } else {
            ColorRole::Warn
        };
        let bx = draw_badge(ctx.buf, inner.x, inner.y, ctx.design, "● REC", dot_role);
        let digit_style = Style::default()
            .fg(ctx.design.color(ColorRole::Danger))
            .add_modifier(Modifier::BOLD);
        draw_pixel_digits(
            ctx.buf,
            bx + 2,
            inner.y,
            inner.width.saturating_sub(bx - inner.x + 2),
            &self.elapsed_str,
            digit_style,
        );

        let meta_y = inner.y + 3;
        let mode_str = format!(
            "{} ({}) · {}",
            if self.session.kind == "webcam" {
                "Webcam"
            } else {
                "Screen"
            },
            self.session.quality.as_str(),
            self.size_str
        );
        let _ = put_trunc(
            ctx.buf,
            inner.x,
            meta_y,
            &mode_str,
            inner.width,
            ctx.design.style(TextStyle::Dim),
        );

        // Audio mixer section
        let aud_y = meta_y + 2;
        let _ = put_trunc(
            ctx.buf,
            inner.x,
            aud_y,
            "AUDIO MIX (live · zero restart)",
            inner.width,
            ctx.design.style(TextStyle::Dim),
        );
        let mut ax = inner.x;
        for (hit_id, key_lbl, mode, name) in [
            (10usize, "1", AudioMode::Off, "Off"),
            (11, "2", AudioMode::Mic, "Mic"),
            (12, "3", AudioMode::System, "System"),
            (13, "4", AudioMode::Both, "Both"),
        ] {
            let active = self.session.audio == mode;
            let pill = format!("[{key_lbl} {name}]");
            let st = if active {
                Style::default()
                    .fg(ctx.design.color(ColorRole::Bg))
                    .bg(ctx.design.color(ColorRole::Accent))
                    .add_modifier(Modifier::BOLD)
            } else {
                ctx.design.style(TextStyle::Body)
            };
            let w = pill.len() as u16;
            if ax + w <= inner.right() {
                let _ = put(ctx.buf, ax, aud_y + 1, &pill, w, st);
                self.hits.push((Rect::new(ax, aud_y + 1, w, 1), hit_id));
                ax += w + 1;
            }
        }

        // Webcam PiP controls + mini-monitor preview
        let cam_y = aud_y + 3;
        if cam_y + 5 < inner.bottom() {
            let _ = put_trunc(
                ctx.buf,
                inner.x,
                cam_y,
                "WEBCAM PiP (animated glide)",
                inner.width,
                ctx.design.style(TextStyle::Dim),
            );
            let vis = if self.session.cam_visible {
                "● SHOWN"
            } else {
                "○ HIDDEN"
            };
            let sticky = if self.session.cam_sticky {
                "● ALL WS"
            } else {
                "○ THIS WS"
            };
            let mir = if self.session.cam_mirror {
                "● ON"
            } else {
                "○ OFF"
            };
            let pip_w = inner.width.saturating_sub(20);
            let half_w = pip_w / 2;
            let _ = put_trunc(
                ctx.buf,
                inner.x,
                cam_y + 1,
                &format!("[v] Cam: {vis}  [s] Sticky: {sticky}"),
                pip_w,
                ctx.design.style(TextStyle::Body),
            );
            self.hits
                .push((Rect::new(inner.x, cam_y + 1, half_w, 1), 20));
            self.hits.push((
                Rect::new(inner.x + half_w, cam_y + 1, pip_w - half_w, 1),
                21,
            ));
            let _ = put_trunc(
                ctx.buf,
                inner.x,
                cam_y + 2,
                &format!(
                    "[m] Mirror: {mir}  [z] Size: {}",
                    self.session.cam_size.as_str().to_uppercase()
                ),
                pip_w,
                ctx.design.style(TextStyle::Body),
            );
            self.hits
                .push((Rect::new(inner.x, cam_y + 2, half_w, 1), 22));
            self.hits.push((
                Rect::new(inner.x + half_w, cam_y + 2, pip_w - half_w, 1),
                23,
            ));
            let _ = put_trunc(
                ctx.buf,
                inner.x,
                cam_y + 3,
                &format!(
                    "[c] Corner: {} (TL/TR/BL/BR/CTR)",
                    self.session.cam_corner.short()
                ),
                pip_w,
                ctx.design.style(TextStyle::Code),
            );
            self.hits
                .push((Rect::new(inner.x, cam_y + 3, pip_w, 1), 24));

            if inner.width >= 48 {
                self.draw_mini_monitor(ctx, inner.right().saturating_sub(18), cam_y);
            }
        }

        let footer_y = inner.bottom().saturating_sub(1);
        if self.fullscreen_active && footer_y > cam_y + 5 {
            let _ = put_trunc(
                ctx.buf,
                inner.x,
                footer_y - 1,
                "▲ Fullscreen window covers PiP · [u] Unfullscreen",
                inner.width,
                Style::default()
                    .fg(ctx.design.color(ColorRole::Warn))
                    .add_modifier(Modifier::BOLD),
            );
            self.hits
                .push((Rect::new(inner.x, footer_y - 1, inner.width, 1), 30));
        }
        let _ = put_trunc(
            ctx.buf,
            inner.x,
            footer_y,
            &self.status_note,
            inner.width,
            ctx.design.style(TextStyle::Dim),
        );
    }

    fn hit(&self, _area: Rect, x: u16, y: u16, _design: &Design) -> Option<usize> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom())
            .map(|(_, id)| *id)
    }

    fn click(&mut self, row: Option<usize>) -> Outcome {
        match row {
            Some(id) => self.apply_action(id, self.reduced_motion),
            None => Outcome::Continue,
        }
    }

    fn key(&mut self, key: KeyEvent, design: &Design) -> Outcome {
        if key.kind != KeyEventKind::Press {
            return Outcome::Continue;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let plain = !ctrl && !alt;
        let reduced = design.reduced_motion();
        match key.code {
            KeyCode::Esc => Outcome::Done(hayato_ui::app::exit::ESCAPE),
            KeyCode::Char('q') if plain => Outcome::Done(hayato_ui::app::exit::ESCAPE),
            KeyCode::Char(' ') | KeyCode::Enter if plain || key.code == KeyCode::Enter => {
                super::trigger_stop();
                Outcome::Done(hayato_ui::app::exit::OK)
            }
            KeyCode::Char('1') if plain => self.apply_action(10, reduced),
            KeyCode::Char('2') if plain => self.apply_action(11, reduced),
            KeyCode::Char('3') if plain => self.apply_action(12, reduced),
            KeyCode::Char('4') if plain => self.apply_action(13, reduced),
            KeyCode::Char('v' | 'V') if plain => self.apply_action(20, reduced),
            KeyCode::Char('s' | 'S') if plain => self.apply_action(21, reduced),
            KeyCode::Char('m' | 'M') if plain => self.apply_action(22, reduced),
            KeyCode::Char('z' | 'Z') if plain => self.apply_action(23, reduced),
            KeyCode::Char('c' | 'C') if plain => self.apply_action(24, reduced),
            KeyCode::Char('u' | 'U') if plain => self.apply_action(30, reduced),
            _ => Outcome::Continue,
        }
    }

    fn header(&self) -> Option<&Header> {
        Some(&self.header)
    }

    fn keybar(&self) -> Option<&[KeyHint]> {
        Some(&self.keybar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hayato_ui::{App, Header};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn live_hud_renders_cleanly() {
        let mut screen = LiveHudScreen::for_test();
        let mut app = App::new(Header::new("Hayato"))
            .design(Design::solarized().with_reduced_motion(true))
            .screen(&mut screen);
        let mut term = Terminal::new(TestBackend::new(66, 20)).unwrap();
        term.draw(|f| app.render(f)).unwrap();
        let out = hayato_ui::screen(term.backend().buffer());
        assert!(out.contains("Live recording"));
        assert!(out.contains("AUDIO MIX"));
        assert!(out.contains("WEBCAM PiP"));
        assert!(
            !screen.hits.is_empty(),
            "HUD should record clickable hit regions"
        );
        // Audio pills 10..=13 are clickable.
        let (mic_rect, mic_id) = screen
            .hits
            .iter()
            .copied()
            .find(|(_, id)| *id == 11)
            .expect("Mic pill hit region");
        assert_eq!(
            screen.hit(
                Rect::new(0, 0, 66, 20),
                mic_rect.x,
                mic_rect.y,
                &Design::solarized()
            ),
            Some(mic_id)
        );
    }
}
