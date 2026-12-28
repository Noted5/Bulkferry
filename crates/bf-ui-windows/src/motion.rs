//! Movement. Everything here explains a change: where a page comes from, what was switched, how something ended.
//!
//! Windows moves the parts itself, smoothly and without work for this program. A spring is made of phases: past the
//! target, and back to it. Small parts take less than 300 ms, whole pages a bit more. If somebody has switched
//! animations off in Windows, nothing here moves.

use std::time::Duration;
use windows_reactor::*;

/// One phase: where the content is at its end, and how long it takes to get there.
#[derive(Clone, Copy, PartialEq)]
pub struct Phase {
    x: f64,
    scale: f64,
    opacity: f64,
    time: u64,
    /// The same for the opacity.
    fade: u64,
}

const fn phase(x: f64, scale: f64, opacity: f64, time: u64) -> Phase {
    Phase {
        x,
        scale,
        opacity,
        time,
        fade: time,
    }
}

/// Comes to rest, and can be read long before that.
const fn arrive(time: u64, fade: u64) -> Phase {
    Phase { time, fade, ..REST }
}

const REST: Phase = phase(0.0, 1.0, 1.0, 0);

/// Already there.
pub const HERE: &[Phase] = &[REST];
/// A new row, person or field, while the others make room for it.
pub const JOIN: &[Phase] = &[phase(0.0, 0.94, 0.0, 0), arrive(220, 160)];
/// Done: it lands like something with weight.
pub const LAND: &[Phase] = &[
    phase(0.0, 0.4, 0.0, 0),
    phase(0.0, 1.12, 1.0, 180),
    phase(0.0, 0.97, 1.0, 100),
    phase(0.0, 1.0, 1.0, 90),
];
/// Not done: a short shake of the head.
pub const SHAKE: &[Phase] = &[
    phase(0.0, 1.0, 0.0, 0),
    phase(-7.0, 1.0, 1.0, 110),
    phase(6.0, 1.0, 1.0, 90),
    phase(-3.0, 1.0, 1.0, 80),
    phase(0.0, 1.0, 1.0, 80),
];
/// Still at work, for as long as it is on screen.
pub const BREATHE: &[Phase] = &[phase(0.0, 1.0, 1.0, 900), phase(0.0, 0.94, 0.4, 900)];

/// Rows and people make room for each other. Windows could also bring in new ones (`AddDelete`), but it waits for half
/// a second before that, so [`JOIN`] does it.
pub const ROWS: [ThemeTransition; 1] = [ThemeTransition::Reposition];

/// How a page comes in.
#[derive(Clone, Copy, PartialEq)]
pub enum Arrive {
    /// It is simply there.
    Here,
    /// From the right, because it lies deeper.
    Deeper,
    /// From the left, on the way back.
    Back,
    /// The same page in other colours.
    Recoloured,
    /// It pops up over the main screen.
    Pop,
    /// The main screen is back, because what popped up is closed.
    Close,
}

/// A page on its way in or out. A new one lies a little beside its place at first. Then it gets one push, and Windows
/// moves it all the way: it starts fast and slows down gently. The old one fades out below it, so the window is never
/// empty in between.
#[derive(Clone, PartialEq)]
pub struct Page {
    pub arrive: Arrive,
    pub leaving: bool,
    pub still: bool,
    pub content: View,
}

pub struct Turning {
    area: ElementRef<Grid>,
    /// Where it starts. Zero as soon as it is pushed.
    beside: f64,
    /// How large it is. What pops up starts smaller, and grows in one go: a bounce would halt for a moment.
    size: f64,
    there: bool,
    push: Option<ComponentTimer>,
}

pub enum Turn {
    /// Windows has given the page its place.
    Laid,
    Push,
}

impl Component for Turning {
    type Input = Page;
    type Message = Turn;

    fn create(input: &Page, _context: &ComponentContext<Self>) -> Self {
        Self {
            area: ElementRef::new(),
            beside: match input.arrive {
                _ if input.still => 0.0,
                Arrive::Here | Arrive::Recoloured | Arrive::Pop | Arrive::Close => 0.0,
                Arrive::Deeper => 24.0,
                Arrive::Back => -24.0,
            },
            size: if input.arrive == Arrive::Pop && !input.still {
                0.9
            } else {
                1.0
            },
            there: input.still || input.arrive == Arrive::Here,
            push: None,
        }
    }

    fn update(&mut self, turn: Turn, context: &ComponentContext<Self>) {
        match turn {
            // Two pictures later the page is known everywhere, and Windows can lead it from there.
            Turn::Laid if self.push.is_none() && !self.there => {
                self.push = Some(context.set_timeout(Duration::from_millis(30), Turn::Push));
            }
            Turn::Laid => {}
            Turn::Push => (self.beside, self.size, self.there) = (0.0, 1.0, true),
        }
    }

    fn view(&self, input: &Page, context: &mut ViewContext<Self>) -> View {
        let (area, laid) = (self.area.clone(), context.callback(|()| Turn::Laid));
        context.use_effect_guard("laid", (), move || {
            area.observe_composition_host(move |event| {
                let (CompositionHostEvent::Ready { width, .. } | CompositionHostEvent::Metrics { width, .. }) = event;
                if width > 0.0 {
                    laid.call(());
                }
            })
        });
        // Movement and fading need a part each: Windows drops the fading of a part that it moves.
        let page = Border::new()
            .margin(Thickness::new(self.beside, 0.0, -self.beside, 0.0))
            .transitions([ThemeTransition::Reposition])
            .content(input.content.clone());
        // The old page takes longer to go, so that one of the two can always be seen.
        let time = match input.leaving {
            _ if input.still => 0,
            true => 230,
            false => 130,
        };
        // What popped up shrinks a little when it is closed.
        let closed = input.leaving && input.arrive == Arrive::Close;
        let size = if closed { 0.94 } else { self.size };
        Border::new()
            .is_hit_test_visible(!input.leaving)
            .scale(size, size)
            .scale_transition(Duration::from_millis(260))
            .opacity(if self.there && !input.leaving { 1.0 } else { 0.0 })
            .opacity_transition(Duration::from_millis(time))
            .content(Grid::new().element_ref(&self.area).children((page,)))
            .into()
    }
}

/// Plays phases once as soon as the content appears. [`BREATHE`] starts over at the end.
#[derive(Clone, PartialEq)]
pub struct Play {
    pub phases: &'static [Phase],
    pub still: bool,
    pub content: View,
}

pub struct Playing {
    /// Those from the beginning. What appears later does not play again.
    phases: &'static [Phase],
    at: usize,
    timer: Option<ComponentTimer>,
}

impl Component for Playing {
    type Input = Play;
    type Message = ();

    fn create(input: &Play, context: &ComponentContext<Self>) -> Self {
        // The first phase must be on the screen before the second one can lead away from it.
        let phases = input.phases;
        let moves = !input.still && phases.len() > 1;
        let timer = moves.then(|| context.set_timeout(Duration::from_millis(16), ()));
        Self { phases, at: 0, timer }
    }

    fn update(&mut self, (): (), context: &ComponentContext<Self>) {
        let (phases, count) = (self.phases, self.phases.len());
        self.at = if phases == BREATHE {
            (self.at + 1) % count
        } else {
            self.at + 1
        };
        let more = self.at + 1 < count || phases == BREATHE;
        self.timer = more.then(|| context.set_timeout(Duration::from_millis(phases[self.at].time), ()));
    }

    fn view(&self, input: &Play, _context: &mut ViewContext<Self>) -> View {
        if input.still {
            return Border::new().content(input.content.clone()).into();
        }
        let now = self.phases.get(self.at).copied().unwrap_or(REST);
        let time = Duration::from_millis(now.time);
        Border::new()
            .translation(now.x, 0.0)
            .translation_transition(time)
            .scale(now.scale, now.scale)
            .scale_transition(time)
            .opacity(now.opacity)
            .opacity_transition(Duration::from_millis(now.fade))
            .content(input.content.clone())
            .into()
    }
}

pub fn play(phases: &'static [Phase], still: bool, content: impl Into<View>) -> View {
    View::component::<Playing>(Play {
        phases,
        still,
        content: content.into(),
    })
}

/// The filled part of a progress bar. It follows the numbers evenly, and rests as soon as it has reached the last one.
#[derive(Clone, PartialEq)]
pub struct Fill {
    /// How far it is pushed back.
    pub missing: f64,
    pub still: bool,
    pub content: View,
}

pub struct Flow {
    missing: f64,
    timer: Option<ComponentTimer>,
}

/// Two pictures on most screens. Windows fills in the one between.
const TICK: Duration = Duration::from_millis(30);

impl Component for Flow {
    type Input = Fill;
    type Message = ();

    fn create(input: &Fill, _context: &ComponentContext<Self>) -> Self {
        Self {
            missing: input.missing,
            timer: None,
        }
    }

    fn input_changed(&mut self, input: &Fill, context: &ComponentContext<Self>) {
        // Less than a pixel is not worth any work. That is every step of a big transfer.
        if input.still || (input.missing - self.missing).abs() < 1.0 {
            (self.missing, self.timer) = (input.missing, None);
        } else if self.timer.is_none() {
            self.timer = Some(context.set_timeout(TICK, ()));
        }
    }

    fn update(&mut self, (): (), context: &ComponentContext<Self>) {
        let rest = context.input().missing - self.missing;
        if rest.abs() < 1.0 {
            (self.missing, self.timer) = (context.input().missing, None);
        } else {
            self.missing += rest * 0.15;
            self.timer = Some(context.set_timeout(TICK, ()));
        }
    }

    fn view(&self, input: &Fill, _context: &mut ViewContext<Self>) -> View {
        let mut border = Border::new().translation(-self.missing, 0.0);
        if !input.still {
            border = border.translation_transition(TICK);
        }
        border.content(input.content.clone()).into()
    }
}

pub fn flow(missing: f64, still: bool, content: impl Into<View>) -> View {
    View::component::<Flow>(Fill {
        missing,
        still,
        content: content.into(),
    })
}

/// Follows its place like something on a spring.
#[derive(Clone, PartialEq)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub still: bool,
    pub content: View,
}

pub struct Spring {
    /// Where it is or moves to right now, and in what time.
    shown: (f64, f64),
    time: Duration,
    target: (f64, f64),
    timer: Option<ComponentTimer>,
}

impl Component for Spring {
    type Input = Place;
    type Message = ();

    fn create(input: &Place, _context: &ComponentContext<Self>) -> Self {
        let place = (input.x, input.y);
        Self {
            shown: place,
            time: Duration::ZERO,
            target: place,
            timer: None,
        }
    }

    fn input_changed(&mut self, input: &Place, context: &ComponentContext<Self>) {
        let place = (input.x, input.y);
        if place == self.target {
            return;
        }
        // A longer way takes longer and swings further, but only a little.
        let (dx, dy) = (place.0 - self.target.0, place.1 - self.target.1);
        let far = dx.hypot(dy);
        let over = (far * 0.05).clamp(1.0, 5.0) / far;
        self.target = place;
        if input.still {
            self.shown = place;
            return;
        }
        self.shown = (place.0 + dx * over, place.1 + dy * over);
        self.time = Duration::from_millis(130 + (far * 0.3).min(60.0) as u64);
        // A new target in the middle of a swing simply takes over from there.
        self.timer = Some(context.set_timeout(self.time, ()));
    }

    fn update(&mut self, (): (), _context: &ComponentContext<Self>) {
        (self.shown, self.time, self.timer) = (self.target, Duration::from_millis(110), None);
    }

    fn view(&self, input: &Place, _context: &mut ViewContext<Self>) -> View {
        let mut border = Border::new().translation(self.shown.0, self.shown.1);
        if !input.still {
            border = border.translation_transition(self.time);
        }
        border.content(input.content.clone()).into()
    }
}

pub fn spring(x: f64, y: f64, still: bool, content: impl Into<View>) -> View {
    View::component::<Spring>(Place {
        x,
        y,
        still,
        content: content.into(),
    })
}
