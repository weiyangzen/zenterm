//! Prompt gutter ticks (canon §11): a 2 px bar flush left in a 6 px gutter spanning each
//! command block, from its prompt line through its output. Emerald for exit 0, coral for a
//! non-zero exit, accent (pulsing unless Reduce Motion) while running, muted at 50% when the
//! end mark never arrived.
use zenterm_view_api::{DesignTokens, Rgba};
use zenterm_vt::PromptMark;

/// Outcome of one command block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickState {
    /// Exit status 0.
    Ok,
    /// Non-zero exit status.
    Err(i32),
    /// The command is still running (latest block only).
    Running,
    /// No end mark / no exit code.
    Unknown,
}

/// One tick: grid lines `start..=end` (scrollback negative, 0 = top of screen).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tick {
    pub start: i32,
    pub end: i32,
    pub state: TickState,
}

/// Build ticks from prompt marks (oldest first). `cursor_line` closes the latest block.
/// A prompt that never ran a command (the live, idle prompt) gets no tick.
pub fn compute(marks: &[(i32, PromptMark)], cursor_line: i32) -> Vec<Tick> {
    struct Open {
        start: i32,
        ran: bool,
        state: Option<TickState>,
        last: i32,
    }
    let mut ticks = Vec::new();
    let mut open: Option<Open> = None;
    let close = |o: Open, end: i32, live: bool, ticks: &mut Vec<Tick>| {
        if !o.ran && o.state.is_none() {
            return;
        }
        let state = o.state.unwrap_or(if live {
            TickState::Running
        } else {
            TickState::Unknown
        });
        ticks.push(Tick {
            start: o.start,
            end: end.max(o.start),
            state,
        });
    };
    for &(line, mark) in marks {
        match mark {
            PromptMark::PromptStart => {
                if let Some(o) = open.take() {
                    close(o, line - 1, false, &mut ticks);
                }
                open = Some(Open {
                    start: line,
                    ran: false,
                    state: None,
                    last: line,
                });
            }
            PromptMark::CommandStart => {}
            PromptMark::OutputStart => {
                let o = open.get_or_insert(Open {
                    start: line,
                    ran: false,
                    state: None,
                    last: line,
                });
                o.ran = true;
                o.last = o.last.max(line);
            }
            PromptMark::CommandEnd { exit } => {
                if let Some(o) = open.as_mut() {
                    o.state = Some(match exit {
                        Some(0) => TickState::Ok,
                        Some(code) => TickState::Err(code),
                        None => TickState::Unknown,
                    });
                    o.last = o.last.max(line);
                }
            }
        }
    }
    if let Some(o) = open.take() {
        let end = if o.state.is_some() {
            o.last.min(cursor_line)
        } else {
            cursor_line
        };
        close(o, end, true, &mut ticks);
    }
    ticks
}

/// Tick colour for `state`. `pulse` ∈ [0, 1] is the running-tick phase (1 = full opacity);
/// pass 1.0 under Reduce Motion.
pub fn tick_color(state: TickState, tokens: &DesignTokens, pulse: f32) -> Rgba {
    match state {
        TickState::Ok => tokens.semantic.success,
        TickState::Err(_) => tokens.semantic.error,
        TickState::Running => tokens.focus_ring.alpha(0.4 + 0.6 * pulse.clamp(0.0, 1.0)),
        TickState::Unknown => tokens.text.muted.alpha(0.5),
    }
}

/// Pulse phase for `elapsed_ms` (sine between 40% and 100% opacity over `period_ms`); 1.0
/// when motion is reduced.
pub fn pulse_phase(elapsed_ms: u64, period_ms: u32, reduce_motion: bool) -> f32 {
    if reduce_motion || period_ms == 0 {
        return 1.0;
    }
    let t = (elapsed_ms % u64::from(period_ms)) as f32 / period_ms as f32;
    0.5 + 0.5 * (t * std::f32::consts::TAU).cos()
}

#[cfg(test)]
mod tests {
    use super::*;
    use PromptMark::*;

    fn marks() -> Vec<(i32, PromptMark)> {
        vec![
            (0, PromptStart),
            (0, CommandStart),
            (1, OutputStart),
            (4, CommandEnd { exit: Some(0) }),
            (4, PromptStart),
            (5, OutputStart),
            (6, CommandEnd { exit: Some(2) }),
            (7, PromptStart),
            (8, OutputStart),
        ]
    }

    #[test]
    fn prompt_tick_colors() {
        let ticks = compute(&marks(), 10);
        assert_eq!(
            ticks,
            vec![
                Tick {
                    start: 0,
                    end: 3,
                    state: TickState::Ok
                },
                Tick {
                    start: 4,
                    end: 6,
                    state: TickState::Err(2)
                },
                Tick {
                    start: 7,
                    end: 10,
                    state: TickState::Running
                },
            ]
        );
        for t in [DesignTokens::dark(), DesignTokens::light()] {
            assert_eq!(
                tick_color(TickState::Ok, &t, 1.0),
                t.semantic.success,
                "emerald exit 0"
            );
            assert_eq!(
                tick_color(TickState::Err(2), &t, 1.0),
                t.semantic.error,
                "coral nonzero"
            );
            assert_eq!(
                tick_color(TickState::Running, &t, 1.0),
                t.focus_ring,
                "accent running"
            );
            assert_eq!(tick_color(TickState::Unknown, &t, 1.0), t.text.muted.alpha(0.5));
            // Pulse dims to 40%, but Reduce Motion pins it static at 100%.
            assert!(tick_color(TickState::Running, &t, 0.0).a < t.focus_ring.a);
            assert_eq!(pulse_phase(800, 1600, true), 1.0);
        }
        assert!((pulse_phase(0, 1600, false) - 1.0).abs() < 1e-6);
        assert!(pulse_phase(800, 1600, false) < 1e-6);
    }

    #[test]
    fn idle_prompt_has_no_tick() {
        assert!(compute(&[(0, PromptStart), (0, CommandStart)], 0).is_empty());
        // Missing end mark on an older block → unknown.
        let t = compute(&[(0, PromptStart), (1, OutputStart), (3, PromptStart)], 3);
        assert_eq!(
            t,
            vec![Tick {
                start: 0,
                end: 2,
                state: TickState::Unknown
            }]
        );
    }
}
