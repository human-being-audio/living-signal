//! A control and the fader of its lane both turn the same setting.

use project::{Address, Edit, Id, Parameter, What, Within, parameter::AMOUNT};
use rune::{Align, Cursor, Drag, El, Key, KeyEvent, Phase, Side, col, el, row, text};
use std::collections::HashMap;
use studio::{Command, Setting, parameter_text, parse_parameter};

use crate::{
    Window,
    lane::keyed,
    theme::{self, Theme},
    transport::{button, list},
    window::Menu,
};

const WIDTH: f32 = 226.0;

#[derive(Clone, Copy)]
struct Dial {
    part: Id,
    knob: Parameter,
}

pub(crate) struct Adjustment {
    dial: Dial,
    start: f64,
    value: f64,
    typed: String,
    hand: Option<studio::Touch>,
}

impl Adjustment {
    fn new(dial: Dial, start: f64) -> Self {
        Self {
            dial,
            start,
            value: start,
            typed: String::new(),
            hand: None,
        }
    }

    fn end(&self, window: &mut Window, cancelled: bool) {
        if let Some(hand) = self.hand {
            window.act(if cancelled {
                Command::CancelTouch(hand)
            } else {
                Command::Lift(hand)
            });
            return;
        }
        let lane = self.dial.lane(window);
        if cancelled {
            if lane.is_none() {
                self.dial.set(window, self.dial.value(window), true);
            }
        } else if lane.is_none()
            || (!window.studio.is_playing() && self.start.to_bits() != self.value.to_bits())
        {
            self.dial.set(window, self.value, false);
        }
    }

    fn is_for(&self, dial: Dial) -> bool {
        self.dial.part == dial.part && self.dial.knob.key == dial.knob.key
    }
}

impl Window {
    /// Preview an uncommitted drag as well as a recorded or held move.
    pub(super) fn readings(&self) -> HashMap<(Id, u32), f64> {
        let p = self.studio.project();
        let lanes = std::cell::OnceCell::new();
        p.heard_controls(|part, knob| {
            let dial = Dial { part, knob };
            if let Some(change) = self
                .adjusting
                .as_ref()
                .filter(|a| a.is_for(dial) && a.typed.is_empty())
            {
                return Some(change.value);
            }
            let known = lanes.get_or_init(|| {
                p.controls
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| match &c.turns.what {
                        What::Name(key) => Some(((c.turns.part, key.as_str()), i)),
                        What::Number(_) => None,
                    })
                    .collect::<HashMap<_, _>>()
            });
            self.studio.control_value(*known.get(&(part, knob.key))?)
        })
    }

    /// Open the controls of a particular device in the chain.
    pub fn show_controls(&mut self, track: usize, slot: usize) {
        self.show_devices(track);
        let device = self
            .studio
            .project()
            .strip(track)
            .and_then(|strip| strip.devices.get(slot));
        self.layer = device.and_then(|device| device.layer);
        self.menu = device
            .filter(|device| !device.parameters().is_empty())
            .map(|device| Menu::Controls(device.id));
    }

    pub(crate) fn typing_knob(&self) -> bool {
        self.adjusting.as_ref().is_some_and(|a| !a.typed.is_empty())
    }

    pub(crate) fn close_controls(&mut self) {
        if let Some(old) = self.adjusting.take()
            && old.typed.is_empty()
        {
            old.end(self, true);
        }
        self.menu = None;
    }
}

impl Dial {
    fn key(self) -> String {
        format!("knob-{}-{}", self.part.get(), self.knob.key)
    }

    fn lane(self, window: &Window) -> Option<usize> {
        window.studio.project().controls.iter().position(|control| {
            control.turns.part == self.part
                && matches!(&control.turns.what, What::Name(key) if key == self.knob.key)
        })
    }

    fn value(self, window: &Window) -> f64 {
        self.lane(window)
            .and_then(|i| window.studio.control_value(i))
            .or_else(|| {
                let project = window.studio.project();
                if self.knob.key == AMOUNT.key {
                    return Some(project.macro_knob(self.part)?.value);
                }
                Some(self.knob.base(&project.device(self.part)?.settings))
            })
            .unwrap_or(self.knob.usual)
    }

    fn set(self, window: &mut Window, value: f64, trying: bool) {
        let project = window.studio.project();
        let present = if self.knob.key == AMOUNT.key {
            project.macro_knob(self.part).is_some()
        } else {
            project.device(self.part).is_some()
        };
        if !value.is_finite() || !present {
            return;
        }
        let value = self.knob.limited(value);
        if let Some(control) = self.lane(window) {
            if !trying || window.studio.is_playing() {
                window.act(Command::Turn { control, value });
            }
        } else {
            let change = Edit::set(self.part, self.knob.key, value);
            let just_hear = trying || self.value(window).to_bits() == value.to_bits();
            window.act(if just_hear {
                Command::Try(change)
            } else {
                Command::Edit(change)
            });
        }
    }

    fn drag(self, window: &mut Window, drag: &Drag) {
        match drag.phase {
            Phase::Down if drag.clicks == 2 => {
                window.adjusting = None;
                self.set(window, self.knob.usual, false);
            }
            Phase::Down => {
                let mut pull = Adjustment::new(self, self.value(window));
                pull.hand = self.lane(window).and_then(|i| window.studio.touch(i));
                window.adjusting = Some(pull);
            }
            Phase::Move => {
                let Some(moving) = window.adjusting.as_mut().filter(|a| a.is_for(self)) else {
                    return;
                };
                let scale = if drag.press_mods.shift { 0.1 } else { 1.0 };
                let by = f64::from(drag.dx / WIDTH) * scale;
                let knob = Setting::from(self.knob);
                let value = if by == 0.0 {
                    moving.start
                } else {
                    knob.at(knob.share(moving.start) + by)
                };
                if moving.value.to_bits() == value.to_bits() {
                    return;
                }
                moving.value = value;
                if let Some(hand) = moving.hand {
                    window.act(Command::Touch { hand, value });
                } else if self.lane(window).is_none() {
                    self.set(window, value, true);
                }
            }
            Phase::Up => {
                let Some(moving) = window.adjusting.take_if(|a| a.is_for(self)) else {
                    return;
                };
                moving.end(window, drag.cancelled());
            }
        }
    }

    fn step(self, window: &mut Window, by: i32, fine: bool) {
        let setting = Setting::from(self.knob);
        let change = keyed(&setting, fine) * f64::from(by);
        let value = setting.at(setting.share(self.value(window)) + change);
        window.adjusting = None;
        self.set(window, value, false);
    }

    fn press(self, window: &mut Window, key: &KeyEvent) -> bool {
        if window
            .adjusting
            .as_ref()
            .is_some_and(|turn| turn.typed.is_empty())
        {
            // Only the drag or closing the panel can end a preview.
            return key.key != Key::Escape;
        }
        let value = self.value(window);
        let mut change = window
            .adjusting
            .take_if(|a| a.is_for(self))
            .unwrap_or_else(|| Adjustment::new(self, value));
        let typed = &mut change.typed;
        match &key.key {
            Key::Text(s)
                if typed.len() + s.len() <= 32
                    && s.chars().all(|c| {
                        c.is_ascii_digit()
                            || ".- %×xHzhkKmsTURNturns".contains(c)
                            || self.knob == project::parameter::ROOT
                                && "ABCDEFGabcdefg#♯()".contains(c)
                    }) =>
            {
                typed.push_str(s);
            }
            Key::Backspace if !typed.is_empty() => {
                typed.pop();
            }
            Key::Enter if !typed.is_empty() => {
                if let Some(number) = parse_parameter(self.knob, typed) {
                    self.set(window, number, false);
                    return true;
                }
            }
            Key::Escape if !typed.is_empty() => return true,
            Key::Up | Key::Right if key.mods.shift => {
                self.step(window, 1, true);
                return true;
            }
            Key::Down | Key::Left if key.mods.shift => {
                self.step(window, -1, true);
                return true;
            }
            _ => {
                if !typed.is_empty() {
                    window.adjusting = Some(change);
                }
                return false;
            }
        }
        if !typed.is_empty() {
            window.adjusting = Some(change);
        }
        true
    }
}

impl Dial {
    fn slider(
        self,
        window: &Window,
        name: &str,
        title: &str,
        heard: Option<f64>,
        theme: &Theme,
    ) -> El {
        let change = window.adjusting.as_ref().filter(|a| a.is_for(self));
        let value = change.map_or_else(|| self.value(window), |a| a.value);
        let typed = change.filter(|a| !a.typed.is_empty());
        let words = typed.map_or_else(|| parameter_text(self.knob, value), |a| a.typed.clone());
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the fill is a share from 0 to 1"
        )]
        let width = WIDTH * Setting::from(self.knob).share(value) as f32;
        let fill = el()
            .absolute(0.0, 0.0)
            .size(width, 28.0)
            .fill(theme.on)
            .a11y_hidden();
        let key = self.key();
        let slider = row()
            .key(key.clone())
            .role("slider")
            .label(name)
            .range_value(self.knob.limited(value), self.knob.least, self.knob.most)
            .a11y_value(self.describe(&words, heard))
            .focusable(true)
            .focus_ring(1.5, 1.0, theme.text)
            .size(WIDTH, 28.0)
            .items_center()
            .px(8.0)
            .fill(theme.panel)
            .clip_rounded(3.0)
            .cursor(Cursor::ResizeEw)
            .child(fill)
            .children(self.mark(heard, theme))
            .child(
                text(title)
                    .font(theme::label())
                    .color(theme.text)
                    .truncate()
                    .shrink(),
            )
            .child(el().grow(1.0))
            .child(
                text(words)
                    .font(theme::label())
                    .color(theme.text)
                    .truncate()
                    .shrink(),
            );
        slider
            .on_step(move |window: &mut Window, by, _| self.step(window, by, false))
            .on_step_limit(move |window: &mut Window, end, _| {
                window.adjusting = None;
                self.set(
                    window,
                    if end { self.knob.most } else { self.knob.least },
                    false,
                );
            })
            .on_set_value(move |window: &mut Window, to, _| self.set(window, to, false))
            .on_focus_change(move |window: &mut Window, focused, _| {
                if !focused {
                    window
                        .adjusting
                        .take_if(|a| a.is_for(self) && !a.typed.is_empty());
                }
            })
            .on_key(move |window: &mut Window, press, _| self.press(window, press))
            .on_drag(move |window: &mut Window, drag, tx| {
                if drag.phase == Phase::Down {
                    tx.focus(&key, false);
                }
                self.drag(window, drag);
            })
    }

    fn switch(self, window: &Window, name: &str, heard: Option<f64>, theme: &Theme) -> El {
        let value = self.value(window);
        let on = value >= 0.5;
        let title = if self.knob == project::parameter::ONE_SHOT {
            "Play mode"
        } else {
            self.knob.name
        };
        let switch = button(&self.key(), name, theme);
        let switch = if self.knob == project::parameter::ONE_SHOT {
            switch
                .description_static("Gate releases on key up. One shot plays to the end.")
                .help("Play mode · Gate or One shot")
        } else {
            switch
        };
        switch
            .role("switch")
            .checked(on)
            .a11y_value(self.describe(&parameter_text(self.knob, value), heard))
            .size(WIDTH, 28.0)
            .fill(if on { theme.on } else { theme.panel })
            .children(self.mark(heard, theme))
            .child(text(title).font(theme::label()).color(theme.text))
            .child(el().grow(1.0))
            .child(
                text(parameter_text(self.knob, value))
                    .font(theme::label())
                    .color(theme.text),
            )
            .press_on_return()
            .on_press(move |window: &mut Window| self.set(window, f64::from(!on), false))
    }

    fn describe(self, words: &str, heard: Option<f64>) -> String {
        match heard {
            Some(v) => format!("{words}, Heard {}", parameter_text(self.knob, v)),
            None => words.to_owned(),
        }
    }

    fn mark(self, heard: Option<f64>, theme: &Theme) -> Option<El> {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the mark stays in the slider"
        )]
        let x = (WIDTH - 4.0) * Setting::from(self.knob).share(heard?) as f32;
        Some(
            el().absolute(x, 23.0)
                .size(4.0, 4.0)
                .fill(theme.text)
                .a11y_hidden(),
        )
    }

    fn automate(self, w: &mut Window) {
        let project = w.studio.project();
        let Some((track, part)) = project.part_at(self.part) else {
            return;
        };
        if let Some(on) = project.strip(track) {
            w.arranged.closed.remove(&on.id);
        }
        let action = match part {
            Within::Device(device) => Command::Automate {
                track,
                device,
                setting: self.knob.id,
            },
            Within::Macro(..) => {
                let Some(source) = project.macro_knob(self.part) else {
                    return;
                };
                Command::Edit(Edit::Automate {
                    at: Address::new(self.part, AMOUNT.key),
                    name: source.name.clone(),
                    value: source.value,
                    line: true,
                })
            }
            _ => return,
        };
        w.act(action);
    }

    fn row(
        self,
        window: &Window,
        called: &str,
        title: &str,
        heard: Option<f64>,
        theme: &Theme,
    ) -> El {
        let lane = self.lane(window);
        let state = if lane.is_some() { ", automated" } else { "" };
        let label = format!("{called} {title}{state}");
        let label_for_menu = label.clone();
        let slider = if self.knob.is_switch() {
            self.switch(window, &label, heard, theme)
        } else {
            self.slider(window, &label, title, heard, theme)
        };
        let held = lane.is_some_and(|at| window.studio.is_held(at));
        let slider = crate::automation::held(slider, held).on_secondary_press(
            move |w: &mut Window, at, tx| {
                let mut p = crate::context::Popup::new(&label_for_menu, self.key());
                p.add("Reset to default", move |w, _| {
                    w.adjusting = None;
                    self.set(w, self.knob.usual, false);
                });
                if self.lane(w).is_none() {
                    p.add("Automate", move |w, _| self.automate(w));
                }
                p.open(w, at, tx);
            },
        );
        let action = if let Some(at) = lane {
            crate::automation::mode(window, at, theme)
        } else {
            button(
                &format!("write-{}", self.key()),
                &format!("Automate {label}"),
                theme,
            )
            .child(text("Automate").font(theme::small()).color(theme.text))
            .press_on_return()
            .on_press(move |window: &mut Window| self.automate(window))
        };
        let row = row().gap(6.0).items_center().child(slider).child(action);
        let Some(value) = heard else { return row };
        let reading = format!("Heard {}", parameter_text(self.knob, value));
        col().gap(2.0).child(row).child(
            text(reading)
                .font(theme::small())
                .color(theme.text)
                .a11y_hidden(),
        )
    }
}

pub(super) fn macro_row(
    window: &Window,
    source: &project::Macro,
    at: usize,
    heard: Option<f64>,
    theme: &Theme,
) -> El {
    let dial = Dial {
        part: source.id,
        knob: AMOUNT,
    };
    dial.row(
        window,
        &format!("Macro {}", at + 1),
        &source.name,
        heard,
        theme,
    )
}

pub(super) fn panel(window: &Window, part: Id, theme: &Theme) -> El {
    let anchor = format!("knobs-{}", part.get());
    let whole = list("knobs", &anchor, (Side::Top, Align::Start), theme)
        .role("dialog")
        .gap(6.0)
        .modal(true, Window::close_controls);
    let project = window.studio.project();
    let Some((track, slot)) = project.device_at(part) else {
        return whole;
    };
    let Some(device) = project.device(part) else {
        return whole;
    };
    let title = window
        .studio
        .names()
        .get(track)
        .and_then(|list| list.get(slot))
        .map_or(device.kind.as_str(), |(name, _)| name.as_str());
    let called = format!("{title} {}", slot + 1);
    let close = button("close-knobs", "Close controls", theme)
        .child(crate::shape::close(theme.text))
        .press_on_return()
        .on_press(Window::close_controls);
    let top = row()
        .items_center()
        .child(text(&called).font(theme::label()).color(theme.text))
        .child(el().grow(1.0))
        .child(close);
    let readings = window.readings();
    let knobs = device.parameters().iter().map(|&knob| {
        Dial { part, knob }.row(
            window,
            &called,
            knob.name,
            readings.get(&(part, knob.id)).copied(),
            theme,
        )
    });
    whole
        .label(format!("{called} controls"))
        .child(top)
        .children(knobs)
        .children(crate::sampler::source_buttons(window, device, theme))
        .children(
            device
                .rack
                .as_ref()
                .map(|_| super::racks::macros_button(part, theme)),
        )
}
