mod files;
mod keys;
mod menu;
pub(crate) use files::{begin_anew, chosen, export, open, save};
pub(crate) use keys::{press, press_first};
pub(crate) use menu::Menu;

use std::{cell::RefCell, collections::HashSet, time::Duration};

use host::Inputs;
use project::{Does, Edit, Id, Onto, Placement, Region};
use rune::{Cx, El, Key, KeyEvent, Live, LiveText, Mods, TextEdit, Tx, col};
use studio::{Command, Now, Press, Studio, place, trigger};
use timing::{MeterMap, Quarters};

use crate::{
    arrangement::{self, Arranged},
    devices, grid,
    inputs::Ears,
    meters::Meters,
    mixer::Turning,
    naming::Naming,
    notes::{self, Open, beats},
    parts::Parts,
    scopes::Scopes,
    spectrum::Spectra,
    theme::{Paint, Theme},
    transport,
    waves::Waves,
};

/// Seconds between looks while anything sounds.
pub(crate) const LOOK: f64 = 1.0 / 60.0;

/// Seconds between looks while a song is only being exported, or its plugins might
/// do something.
pub(crate) const GLANCE: f64 = 0.1;

/// What pressing something on stage does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    #[default]
    Play,
    /// Choose it, for the next pad or knob that is touched.
    Map,
    /// Open the clip in a slot, or put a new one there.
    Edit,
}

/// Which view of the song is shown. It makes no difference to the sound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Showing {
    #[default]
    Launcher,
    Arrangement,
}

/// What is on screen.
pub struct Window {
    pub studio: Studio,
    pub(crate) roll_room: std::cell::Cell<(f32, f32)>,
    pub(crate) gestures: crate::context::Gestures,
    pub(crate) routing: grid::routing::Routing,
    pub(crate) comparison: Option<Box<crate::comparison::Comparison>>,
    /// Part identities at the last command or update from the studio.
    pub(crate) parts: Parts,
    pub(crate) labels: grid::Labels,
    parts_at: u64,
    /// Where the song is. It moves without anything being laid out again.
    pub(crate) place: LiveText,
    pub(crate) bar_hand: Live<[f32; 2]>,
    pub(crate) bar_phase: Live<f32>,
    /// How fast it goes there, which moves in the same way.
    pub(crate) tempo: LiveText,
    /// A time signature that is being typed.
    pub(crate) signature: String,
    /// How far each track is through its clip.
    pub(crate) progress: Vec<Live<f32>>,
    /// What was playing when the window was last drawn, and what had happened.
    seen: (Option<Now>, Quarters, u64, [Option<u32>; 2], HashSet<Id>),
    /// The clips on the Arrangement that are heard right now.
    pub(crate) sounding: HashSet<Id>,
    /// What the sound card last reported, while the list of latencies is open.
    pub(crate) buffers: Option<transport::Buffers>,
    /// The outputs that there were when the list of them was opened, while it is.
    pub(crate) outputs: Option<Vec<studio::Output>>,
    pub(crate) takes: crate::takes::List,
    pub(crate) browser: crate::finding::Browser,
    pub(crate) library: crate::library::Library,
    pub(crate) comp: Option<Box<crate::comping::Editor>>,
    pub(crate) sampler: Option<Box<crate::sampler::Editor>>,
    /// All of what has gone wrong is shown.
    pub(crate) problem_open: bool,
    /// A list of things to choose from is open.
    pub(crate) menu: Option<Menu>,
    pub(crate) rack_result: Option<studio::RackResult>,
    /// What to look for in it.
    pub(crate) search: TextEdit,
    pub(crate) chooser: devices::Chooser,
    pub(crate) push_end: TextEdit,
    /// The track whose devices are shown.
    pub(crate) chain: Option<usize>,
    /// The chain being heard and edited within this track.
    pub(crate) layer: Option<Id>,
    pub(crate) stage: Stage,
    /// The clip whose notes are shown.
    pub(crate) open: Option<Open>,
    /// The same editor while its devices have the floor.
    pub(crate) behind: Option<Box<Open>>,
    pub(crate) showing: Showing,
    pub(crate) arranged: Arranged,
    pub(crate) edit_grid: crate::edit_grid::EditGrid,
    pub(crate) clipboard: crate::selection::Clipboard,
    pub(crate) quantize: notes::quantize::Settings,
    pub(crate) groove: Option<notes::groove::Pattern>,
    pub(crate) selections: crate::selection::Changes,
    /// Where the file lands that somebody holds over the window.
    pub(crate) landing: Option<Onto>,
    pub(crate) anchors: Option<Box<crate::anchors::Preview>>,
    pub(crate) sound_edits: Option<crate::sound_edits::Preview>,
    pub(crate) waves: Waves,
    pub(crate) scopes: Scopes,
    pub(crate) spectra: Spectra,
    /// What every track looks like in the picture that is being drawn.
    pub(crate) paints: RefCell<Vec<Paint>>,
    pub(crate) turning: Option<Turning>,
    pub(crate) adjusting: Option<devices::Adjustment>,
    pub(crate) naming: Naming,
    pub(crate) meters: Meters,
    pub(crate) inputs: Ears,
    /// When the meters were last looked at.
    metered: Option<f64>,
    /// The controllers, for as long as there is a window.
    _inputs: Option<Inputs>,
}

impl std::fmt::Debug for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Window")
            .field("studio", &self.studio)
            .finish_non_exhaustive()
    }
}

impl Window {
    #[must_use]
    pub fn new(studio: Studio) -> Self {
        let mut window = Self {
            comparison: None,
            roll_room: std::cell::Cell::default(),
            gestures: crate::context::Gestures::default(),
            routing: grid::routing::Routing::default(),
            parts: Parts::of(studio.project(), studio.opened()),
            parts_at: studio.news(),
            labels: grid::Labels::of(&studio),
            studio,
            place: LiveText::new(place(Quarters::ZERO, &MeterMap::default())),
            bar_hand: Live::new([0., -18.]),
            bar_phase: Live::new(0.),
            tempo: LiveText::new(String::new()),
            signature: String::new(),
            progress: vec![],
            seen: (None, Quarters::ZERO, 0, [None; 2], HashSet::new()),
            sounding: HashSet::new(),
            buffers: None,
            outputs: None,
            takes: crate::takes::List::default(),
            browser: crate::finding::Browser::default(),
            library: crate::library::Library::default(),
            comp: None,
            sampler: None,
            problem_open: false,
            menu: None,
            rack_result: None,
            search: TextEdit::default(),
            chooser: devices::Chooser::default(),
            push_end: TextEdit::default(),
            chain: None,
            layer: None,
            stage: Stage::Play,
            open: None,
            behind: None,
            showing: Showing::default(),
            arranged: Arranged::default(),
            edit_grid: crate::edit_grid::EditGrid::default(),
            clipboard: crate::selection::Clipboard::default(),
            quantize: notes::quantize::Settings::default(),
            groove: None,
            selections: crate::selection::Changes::default(),
            landing: None,
            anchors: None,
            sound_edits: None,
            waves: Waves::default(),
            scopes: Scopes::default(),
            spectra: Spectra::default(),
            paints: RefCell::default(),
            turning: None,
            adjusting: None,
            naming: Naming::default(),
            meters: Meters::default(),
            inputs: Ears::default(),
            metered: None,
            _inputs: None,
        };
        window.look();
        window
    }

    /// Keep listening to controllers until the window closes.
    #[must_use]
    pub fn listening(self, inputs: Inputs) -> Self {
        Self {
            _inputs: Some(inputs),
            ..self
        }
    }

    pub fn act(&mut self, command: Command) {
        self.gestures.before_command(&command);
        if matches!(command, Command::RackFile(_) | Command::Edit(Edit::Rack(_))) {
            // A failed request must not uncover an older confirmation.
            self.rack_result = None;
        }
        let step = match command {
            Command::Undo => self.studio.undo_step().map(|id| (id, false)),
            Command::Redo => self.studio.redo_step().map(|id| (id, true)),
            _ => None,
        };
        self.takes.hear(&command, &self.studio);
        let cells = notes::layout::Cells::before(self, &command);
        self.studio.act(command);
        if let Some(before) = cells {
            before.follow(self);
        }
        self.hear();
        if let Some((id, forward)) = step {
            self.restore_selection(id, forward);
        }
    }

    /// A song can change between commands, for example when Stop finishes an Open.
    fn hear(&mut self) -> bool {
        self.studio.look();
        self.follow_bounce();
        if self.parts_at != self.studio.news() {
            self.gestures.hover = crate::dragging::Hover::default();
            self.parts_at = self.studio.news();
            self.labels = grid::Labels::of(&self.studio);
            let after = Parts::of(self.studio.project(), self.studio.opened());
            let before = std::mem::take(&mut self.parts);
            self.gestures.after_news(&self.studio, before != after);
            self.follow(&before, &after);
            self.parts = after;
            self.tidy_clips();
            self.check_roll_source();
            self.tidy_notes();
        }
        devices::pad::observe(self);
        self.takes.look(&self.studio);
        self.browser.observe(&self.studio);
        crate::sampler::observe(self);
        crate::comping::observe(self);
        self.tidy_sound_edits();
        self.tidy_anchors();
        self.tidy_transients();
        self.tidy_slices();
        self.tidy_crossfade();
        self.observe_library()
    }

    pub(crate) fn switch_loop(&mut self) {
        let region = self.studio.project().region;
        let on = !region.on;
        self.act(Command::Edit(Edit::Loop(Region { on, ..region })));
    }

    pub(crate) fn switch_metronome(&mut self) {
        self.act(Command::Metronome(!self.studio.has_metronome()));
    }

    /// Start or stop giving pads and knobs something to do.
    pub fn map(&mut self, mapping: bool) {
        self.set_stage(if mapping { Stage::Map } else { Stage::Play });
    }

    pub(crate) fn set_stage(&mut self, stage: Stage) {
        self.leave_expanded();
        self.clear_previews();
        self.stage = stage;
        self.act(Command::Learn(None));
    }

    /// Make something that a pad can also do. While mapping, pressing it chooses
    /// it.
    pub(crate) fn on_stage(&self, button: El, does: Does, theme: &Theme) -> El {
        let button = button.on_press(move |window: &mut Self| match window.stage {
            Stage::Map => window.act(Command::Learn(Some(does))),
            Stage::Play | Stage::Edit => window.act(does.into()),
        });
        if self.stage != Stage::Map {
            return button;
        }
        let button = button.description(self.mapped(does));
        if self.studio.learning() == Some(does) {
            button.border(1.5, theme.text)
        } else {
            button
        }
    }

    /// The pad or knob that does something, to show while mapping.
    pub(crate) fn mapped(&self, does: Does) -> String {
        self.studio.trigger(does).map_or_default(trigger)
    }

    pub(crate) fn show(&mut self, showing: Showing) {
        self.clear_previews();
        if self.showing != showing {
            if let Some(o) = self.open.as_mut().or(self.behind.as_deref_mut()) {
                o.expanded = false;
            }
            self.arranged.forget_rows();
        }
        self.showing = showing;
        self.arranged.revealed_scene = None;
        self.arranged.actions = false;
        self.arranged.selected.clear();
    }

    /// Have a press change things instead of playing them.
    pub fn edit(&mut self) {
        self.set_stage(Stage::Edit);
    }

    pub fn show_arrangement(&mut self) {
        self.show(Showing::Arrangement);
    }

    pub fn show_launcher(&mut self) {
        self.show(Showing::Launcher);
    }

    /// Open a clip, and perhaps select all of its notes.
    pub fn show_notes(&mut self, clip: usize, selected: bool) {
        self.open_clip(clip);
        if let (Some(open), true) = (&mut self.open, selected) {
            open.select_all(self.studio.project());
        }
    }

    /// Show what can be done to all of the song.
    pub const fn show_project(&mut self) {
        self.menu = Some(Menu::Project);
    }

    pub const fn show_problem(&mut self, open: bool) {
        self.problem_open = open;
    }

    pub fn show_latency(&mut self, open: bool) {
        if open {
            self.show_takes(false);
        }
        self.buffers = open.then(|| transport::Buffers::of(&self.studio));
        self.outputs = None;
    }

    /// See what has happened. `true` if the view needs rebuilding.
    pub fn look(&mut self) -> bool {
        let measuring = self.measuring_pitch();
        let browser_changed = self.hear();
        self.scopes.look(&self.studio, self.chain);
        self.spectra.look(&self.studio, self.chain);
        self.progress.resize_with(self.size().0, || Live::new(0.0));
        let now = self.studio.now();
        let position = self.studio.position();
        let bar = self.bar();
        self.follow_bar(position, bar);
        self.place.set(place(position, self.studio.meters()));
        self.tempo.set(self.tempo_words());
        for (track, live) in self.progress.iter().enumerate() {
            live.set(self.studio.progress(track).unwrap_or(0.0));
        }
        let x = beats(position) * self.arranged.beat();
        self.arranged.head.set([x, 0.0]);
        if let Some(open) = &self.open {
            open.place_head(&self.studio);
        }
        let still = now.map(|now| Now {
            position: Quarters::ZERO,
            place: Quarters::ZERO,
            settled: Quarters::ZERO,
            ..now.clone()
        });
        // Only the Launcher shows when each scene would land. Keep the
        // latest times for a switch back, without rebuilding the Arrangement.
        if self.showing == Showing::Arrangement
            && let (Some(before), Some(after)) = (&mut self.seen.0, now)
        {
            before.lands.clone_from(&after.lands);
        }
        // A screen reader is told of every bar.
        let news = self.studio.news();
        let exporting = [self.studio.exporting(), self.studio.bouncing()];
        self.sounding = self.heard_clips();
        let seen = (still, bar, news, exporting, self.sounding.clone());
        let mut changed =
            browser_changed || seen != self.seen || measuring != self.measuring_pitch();
        self.seen = seen;
        if let Some(before) = &mut self.buffers {
            let now = transport::Buffers::of(&self.studio);
            changed |= *before != now;
            *before = now;
        }
        self.inputs.see(&mut self.studio) || changed
    }

    /// How many beats the bar has that is heard.
    pub(crate) fn beats(&self) -> u8 {
        let meter = self.studio.meters().meter_at(self.studio.position());
        meter.unwrap_or_default().beats()
    }

    /// The clips on the Arrangement that the song is in, while it plays.
    fn heard_clips(&self) -> HashSet<Id> {
        let position = self.studio.position();
        let is_here = |placed: &&Placement| {
            let end = placed.at.plus(placed.length).unwrap_or(placed.at);
            placed.at <= position && position < end
        };
        let tracks = self.studio.project().tracks.iter();
        let here = tracks.filter_map(|track| {
            self.parts
                .last_before(track, |p| p.at <= position)
                .filter(is_here)
                .map(|placed| placed.id)
        });
        let is_playing = self.studio.is_playing();
        here.filter(|_| is_playing).collect()
    }

    /// The beat on which the bar began that the song is in.
    pub(crate) fn bar(&self) -> Quarters {
        let (meters, position) = (self.studio.meters(), self.studio.position());
        let bar = meters.bar_at(position);
        bar.and_then(|bar| meters.bar_start(bar))
            .unwrap_or_default()
    }

    /// Show how loud everything is. `true` if that is more than a meter moving.
    #[expect(clippy::cast_possible_truncation, reason = "it is well under a second")]
    fn meter(&mut self, clock: f64) -> bool {
        let seconds = self.metered.replace(clock).map_or(0.0, |last| clock - last);
        let was_over = self.meters.over;
        let levels = self.studio.take_levels();
        self.meters.see(&levels, seconds as f32);
        self.meters.over != was_over
    }

    /// How many seconds later something can have changed by itself. `None` if
    /// nothing does until somebody touches something.
    fn looks_again(&self) -> Option<f64> {
        let studio = &self.studio;
        let is_moving = studio.browsing() || studio.is_sounding() || self.meters.are_falling();
        let is_moving = is_moving || studio.is_listening() || studio.is_capturing();
        if is_moving || studio.is_showing() || studio.reads() > 0 || self.measuring_pitch() {
            Some(LOOK)
        } else if self.buffers.is_some()
            || studio.exporting().is_some()
            || studio.bouncing().is_some()
            || studio.rack_file().is_some()
            || studio.has_plugins()
        {
            Some(GLANCE)
        } else if self.takes.is_open() {
            Some(crate::takes::AGAIN)
        } else {
            None
        }
    }

    fn tidy(&mut self) {
        self.problem_open &= self.studio.problem().is_some();
        self.tidy_lanes();
        self.tidy_naming();
    }

    /// How many tracks and scenes there are.
    pub(crate) fn size(&self) -> (usize, usize) {
        let project = self.studio.project();
        (project.tracks.len(), project.scenes.len())
    }
}

/// Runs before each frame. `true` draws the window again.
pub(crate) fn poll(window: &mut Window, _: f64, tx: &mut Tx) -> bool {
    let mut changed = window.look() | window.meter(tx.clock());
    window.keep_bounce_focus(tx);
    changed |= devices::racks::finished(window, tx);
    changed |= crate::sampler::poll(window, tx);
    changed |= window.show_added_clip(tx);
    changed |= window.takes.look_again(&window.studio, tx.clock());
    window.takes.keep_focus(tx);
    window.keep_library_focus(tx);
    changed |= window.follow_choices(tx);
    // A plugin had no use for these. They do here what they always do.
    for Press {
        text,
        command: cmd,
        shift,
    } in window.studio.take_presses()
    {
        let mods = Mods {
            cmd,
            shift,
            ..Mods::default()
        };
        let key = Key::Text(text);
        let key = KeyEvent { key, mods };
        changed |= press_first(window, &key, tx) || press(window, &key, tx);
    }
    window.tidy();
    window.arranged.release_rows(tx);
    if window.open.as_ref().is_some_and(|o| o.unseen) {
        notes::layout::prepare(window, tx);
    }
    if let Some(pause) = window.looks_again() {
        tx.wake_at(tx.clock() + pause);
    }
    changed
}

fn workspace(window: &Window, size: (f32, f32), theme: &Theme) -> El {
    let room = size.1 - transport::HEIGHT - devices::height(window, size.1);
    window.roll_room.set((size.0, room));
    let mut editor = notes::height(window, room);
    if theme.look != crate::theme::Look::Original {
        editor = editor.min(room.max(0.));
    }
    let height = room - editor;
    let timeline = match window.showing {
        Showing::Launcher if height < 1.0 => None,
        Showing::Launcher => Some(grid::view(window, height, theme)),
        Showing::Arrangement if height < crate::ruler::RULER + 1. => None,
        Showing::Arrangement => Some(arrangement::view(window, theme)),
    };
    let piano = window.open.as_ref().and_then(|open| {
        let clip = window.studio.project().clips.get(open.clip)?;
        let theme = theme.instrument();
        Some(notes::view(window, open, clip, (size.0, editor), &theme))
    });
    col()
        .key("workspace")
        .w(size.0)
        .grow(1.)
        .min_h(0.)
        .min_w(0.)
        .children(timeline)
        .children(piano)
        .children(devices::view(window, size, theme))
}

#[must_use]
pub(crate) fn view(window: &Window, cx: &mut Cx<Window>) -> El {
    let (theme, size) = crate::comparison::surface(window, cx);
    window.waves.turn();
    window.mix_paints(&theme);
    let inset = crate::library::width(window, size.0);
    let content_size = ((size.0 - inset).max(0.), size.1);
    let content = workspace(window, content_size, &theme);
    // Keep the same parent for the workspace so a browser toggle
    // preserves each scroll position, including the one in the roll.
    let body = rune::row()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .children((inset > 0.).then(|| crate::library::dock(window, inset, &theme)))
        .child(content);
    let whole = col()
        .instant_changes()
        .instant_entrances()
        .w_full()
        .h_full()
        .fill(theme.ground)
        .child(transport::view(window, cx, &theme))
        .child(body)
        .children(notes::first::start(window, size, &theme));
    let latencies = |buffers| transport::latencies(window, buffers, size.1, &theme);
    let whole = whole
        .children(window.buffers.map(latencies))
        .children(crate::takes::view(window, size.1, &theme))
        .children(transport::problem(window, &theme))
        .children(crate::edit_grid::menu(window, &theme))
        .children(notes::actions::menu(window, size.1, &theme))
        .children(notes::quantize::view(window, &theme))
        .children(crate::anchors::view(window, size.1, &theme))
        .children(crate::sound_edits::view(window, size.1, &theme))
        .children(notes::sources::menu(window, size.1, &theme))
        .children(arrangement::actions::menu(window, size.1, &theme))
        .children(arrangement::transients::view(window, &theme))
        .children(arrangement::slicing::view(window, size.1, &theme))
        .children(arrangement::crossfade::view(window, &theme))
        .children(crate::finding::view(window, size.1, &theme))
        .children(crate::sampler::view(window, size.1, &theme))
        .children(crate::comping::view(window, size.1, &theme))
        .children(crate::context::view(window, size.1, &theme))
        .children(window.menu.map(|menu| match menu {
            Menu::Project => transport::project(window, size.1, &theme),
            menu => devices::menu(window, menu, size.1, &theme),
        }));
    if let Some(pause) = window.waves.again() {
        cx.wake_at_wall_time(cx.wall_time() + Duration::from_secs_f64(pause));
    }
    crate::comparison::frame(window, whole, size.1, &theme)
}

#[cfg(test)]
mod tests {
    use studio::{Midi, Rehearsal};

    use super::*;
    use crate::jam;

    /// What one still shows is not shown by another that has taken its place.
    #[test]
    fn a_meter_that_falls_goes_with_its_track() {
        let mut meters = Meters::default();
        meters.see(&[[1.0; 2], [0.1; 2], [0.0; 2]], 0.0);
        let shown = |meters: &Meters| -> Vec<f32> {
            let of = |at| meters.level(at).map(|[left, _]| left);
            (0..4).map_while(of).collect()
        };
        let [first, second, mix] = shown(&meters)[..] else {
            panic!("there are two tracks and the mix");
        };
        assert!(first > second && second > mix);
        meters.follow([Some(1), None, Some(2)].into_iter());
        assert_eq!(shown(&meters), [second, mix, mix]);
        meters.see(&[[0.0; 2]; 3], 0.1);
        let [fell, ..] = shown(&meters)[..] else {
            panic!("they are still there");
        };
        assert!(mix < fell && fell < second);
    }

    /// Meters fall for longer than a kick sounds, and nobody plays after that.
    #[test]
    fn the_window_looks_for_as_long_as_there_is_something_to_see() {
        let room = Rehearsal::default();
        let mut window = Window::new(Studio::new(jam(), Box::new(room.clone())));
        let mut clock = 0.0;
        let mut wait = |window: &mut Window, seconds: u32| {
            for _ in 0..seconds * 10 {
                room.wait(4_800);
                clock += 0.1;
                window.look();
                window.meter(clock);
            }
        };
        wait(&mut window, 10);
        assert_eq!(window.looks_again(), None);
        window.show_latency(true);
        assert_eq!(window.looks_again(), Some(GLANCE));
        room.faults(1, 0);
        assert!(window.look(), "a deadline was missed");
        assert!(!window.look(), "the count stayed the same");
        window.show_latency(false);
        room.faults(2, 0);
        assert_eq!(window.looks_again(), None);
        assert!(!window.look(), "the count is hidden");
        window.show_takes(true);
        assert_eq!(window.looks_again(), Some(crate::takes::AGAIN));
        window.show_takes(false);
        window.act(Command::PlayOn(Some(0)));
        let key = 36;
        window.studio.controller().say(Midi::NoteOn {
            channel: 0,
            key,
            velocity: touch::Velocity::from_7_bits(100),
        });
        wait(&mut window, 1);
        assert!(window.meters.are_falling());
        assert_eq!(window.looks_again(), Some(LOOK));
        wait(&mut window, 10);
        assert!(!window.meters.are_falling());
        assert_eq!(window.looks_again(), None);
        window.act(Command::Play);
        assert_eq!(window.looks_again(), Some(LOOK));
    }
}
