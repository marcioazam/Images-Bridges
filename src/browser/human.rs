//! Human pacing of the pointer for the Flow provider (docs/2026-12-11-nanobanana-humano-desempenho.md,
//! D2, D5, D6, A6–A8): the cursor glides to the target along a bent, eased path, lands somewhere
//! inside it (not always on the exact center), pauses, holds the button and releases; scrolling
//! is wheel steps over the scroller. GPT keeps `CdpClient::click_at` (D3).
//!
//! Randomness is a splitmix64 generator seeded by `AZAM_IMAGES_HUMAN_SEED` (a number, or any
//! text hashed to one: a test replays a run) or, without it, by the clock XOR the PID.

use super::BrowserSession;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    sync::{MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::time::{sleep, Instant};

const SEED_ENV: &str = "AZAM_IMAGES_HUMAN_SEED";

/// Reaction time to a visible change before a deliberate click (ms): a practiced user.
const REACTION_MS: (u64, u64) = (120, 260);
/// Pause with the cursor on the target before pressing (ms).
const LANDING_PAUSE_MS: (u64, u64) = (20, 60);
/// How long the button stays down (ms).
const HOLD_MS: (u64, u64) = (50, 95);
/// Gap after each wheel step (ms).
const WHEEL_GAP_MS: (u64, u64) = (30, 70);
/// Distance of one wheel step (px).
const WHEEL_STEP_PX: (f64, f64) = (100.0, 240.0);
/// Cursor travel time bounds (ms) and the terms of Fitts' law, 60 + 90·log2(1 + distance/40): the
/// fast end of a practiced mouse user (the first values, 80 + 120·log2 within 100–450 ms, cost
/// ~0.8 s per click in the fixture; record 2026-12-11-nanobanana-humano-desempenho, D2).
const TRAVEL_MS: (f64, f64) = (90.0, 320.0);
const FITTS_BASE_MS: f64 = 60.0;
const FITTS_SLOPE_MS: f64 = 90.0;
const FITTS_WIDTH_PX: f64 = 40.0;
/// `mouseMoved` events per glide: about one per frame (`MS_PER_MOVE`) within these bounds.
const MOVE_STEPS: (usize, usize) = (6, 20);
const MS_PER_MOVE: f64 = 16.0;
/// Landing offset from the target's center, as a fraction of its size (±).
const LANDING_SPREAD: f64 = 0.25;
/// How far the path's control point leaves the straight line, as a fraction of the distance (±).
const BEND: f64 = 0.10;
/// Noise on every path point but the last (px, ±).
const JITTER_PX: f64 = 1.0;
/// The cursor counts as on a point within this distance (px).
const NEAR_PX: f64 = 1.5;
/// Wheel rounds in a row that left the target where it was, and in all, before giving up.
const WHEEL_IDLE_ROUNDS: u32 = 4;
const WHEEL_MAX_ROUNDS: u32 = 60;
/// Chrome has no cursor until it gets an event: the first glide starts this far up and to the
/// left of its target (px).
const START_LEFT_PX: (f64, f64) = (120.0, 360.0);
const START_ABOVE_PX: (f64, f64) = (60.0, 200.0);

/// splitmix64 (Steele, Lea, Flood 2014): small, fast and good enough to vary a click.
#[derive(Debug, Clone)]
pub(crate) struct Rng(u64);

/// 64-bit FNV-1a: turns a seed text that is not a number into one.
fn fnv1a(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Number text is the seed itself, other text is hashed; empty or missing counts as unset.
fn seed_from(text: Option<&str>, nanos: u64, pid: u32) -> u64 {
    match text.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => text.parse().unwrap_or_else(|_| fnv1a(text)),
        None => nanos ^ u64::from(pid),
    }
}

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub(crate) fn from_env() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos() as u64);
        let text = std::env::var(SEED_ENV).ok();
        Self::new(seed_from(text.as_deref(), nanos, std::process::id()))
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    pub(crate) fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Uniform in [low, high).
    pub(crate) fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    /// A duration in `low..=high` ms.
    pub(crate) fn millis(&mut self, (low, high): (u64, u64)) -> Duration {
        Duration::from_millis(low + self.next_u64() % (high - low + 1))
    }
}

/// Cursor travel time for `distance` px (ms): Fitts' law, clamped.
pub(crate) fn travel_ms(distance: f64) -> f64 {
    (FITTS_BASE_MS + FITTS_SLOPE_MS * (1.0 + distance / FITTS_WIDTH_PX).log2())
        .clamp(TRAVEL_MS.0, TRAVEL_MS.1)
}

/// `mouseMoved` events of a glide that takes `travel` ms.
pub(crate) fn move_count(travel: f64) -> usize {
    ((travel / MS_PER_MOVE).round() as usize).clamp(MOVE_STEPS.0, MOVE_STEPS.1)
}

/// 6t⁵ − 15t⁴ + 10t³: starts and ends slowly, fastest in the middle.
pub(crate) fn smootherstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// The cursor path: the points to move through and how long the whole trip takes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Glide {
    pub points: Vec<(f64, f64)>,
    pub travel: Duration,
}

/// A quadratic Bézier from `from` to `to` bent sideways by up to `bend` of the distance (`BEND`;
/// 0 keeps it on the straight line), walked with `smootherstep` timing; every point but the last
/// gets ±`JITTER_PX` of noise, the last is exactly `to`.
pub(crate) fn plan_glide(from: (f64, f64), to: (f64, f64), bend: f64, rng: &mut Rng) -> Glide {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let distance = dx.hypot(dy);
    let travel = travel_ms(distance);
    let steps = move_count(travel);
    let bend = rng.between(-bend, bend) * distance;
    let (nx, ny) = if distance > 0.0 {
        (-dy / distance, dx / distance)
    } else {
        (0.0, 0.0)
    };
    let control = (
        (from.0 + to.0) / 2.0 + nx * bend,
        (from.1 + to.1) / 2.0 + ny * bend,
    );
    let points = (1..=steps)
        .map(|index| {
            if index == steps {
                return to;
            }
            let s = smootherstep(index as f64 / steps as f64);
            let (a, b, c) = ((1.0 - s) * (1.0 - s), 2.0 * (1.0 - s) * s, s * s);
            (
                a * from.0 + b * control.0 + c * to.0 + rng.between(-JITTER_PX, JITTER_PX),
                a * from.1 + b * control.1 + c * to.1 + rng.between(-JITTER_PX, JITTER_PX),
            )
        })
        .collect();
    Glide {
        points,
        travel: Duration::from_secs_f64(travel / 1000.0),
    }
}

/// Where a click lands: an offset from the target's center in fractions of its size, inside ±25%.
pub(crate) fn draw_landing(rng: &mut Rng) -> (f64, f64) {
    (
        rng.between(-LANDING_SPREAD, LANDING_SPREAD),
        rng.between(-LANDING_SPREAD, LANDING_SPREAD),
    )
}

/// What is left of a pause of `draw` when `since_input` has gone by since the last pointer
/// event (no input yet: all of it): a reaction or a rest counts from the last thing the cursor did,
/// so it overlaps a wait (a menu opening, a hover settling) instead of adding to it.
pub(crate) fn pause_left(draw: Duration, since_input: Option<Duration>) -> Duration {
    since_input.map_or(draw, |since| draw.saturating_sub(since))
}

/// One wheel step: 100–240 px, down or up.
pub(crate) fn wheel_delta(rng: &mut Rng, down: bool) -> f64 {
    let step = rng.between(WHEEL_STEP_PX.0, WHEEL_STEP_PX.1).round();
    if down {
        step
    } else {
        -step
    }
}

/// Where the cursor starts when Chrome has not seen it yet: up and to the left of `target`.
pub(crate) fn first_position(target: (f64, f64), rng: &mut Rng) -> (f64, f64) {
    (
        (target.0 - rng.between(START_LEFT_PX.0, START_LEFT_PX.1)).max(0.0),
        (target.1 - rng.between(START_ABOVE_PX.0, START_ABOVE_PX.1)).max(0.0),
    )
}

pub(crate) fn near(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).hypot(a.1 - b.1) <= NEAR_PX
}

/// The box of a scroller (window coordinates) and the way to turn the wheel over it.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub(crate) struct Wheel {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub down: bool,
}

impl Wheel {
    fn holds(&self, (x, y): (f64, f64)) -> bool {
        (self.left..=self.right).contains(&x) && (self.top..=self.bottom).contains(&y)
    }

    /// A point in the middle half of the box: where a hand would rest to scroll it.
    fn middle(&self, rng: &mut Rng) -> (f64, f64) {
        (
            self.left + (self.right - self.left) * rng.between(0.25, 0.75),
            self.top + (self.bottom - self.top) * rng.between(0.25, 0.75),
        )
    }
}

/// Wheel rounds of one target: gives up when the wheel stops moving it or after too many rounds.
#[derive(Debug, Default)]
pub(crate) struct WheelState {
    rounds: u32,
    idle: u32,
    last: Option<(i64, i64)>,
}

impl WheelState {
    /// Notes where the target is now; `true` while another wheel step is worth taking.
    pub(crate) fn keep_turning(&mut self, at: (f64, f64)) -> bool {
        let seen = (at.0.round() as i64, at.1.round() as i64);
        self.idle = if self.last == Some(seen) {
            self.idle + 1
        } else {
            0
        };
        self.last = Some(seen);
        self.rounds += 1;
        self.idle < WHEEL_IDLE_ROUNDS && self.rounds <= WHEEL_MAX_ROUNDS
    }

    /// The `wheel` to turn for a target at `at`, when there is one and turning still helps.
    pub(crate) fn turn(&mut self, wheel: Option<Wheel>, at: (f64, f64)) -> Option<Wheel> {
        let wheel = wheel?;
        self.keep_turning(at).then_some(wheel)
    }
}

fn mouse_moved(x: f64, y: f64) -> Value {
    json!({"type": "mouseMoved", "x": x, "y": y, "button": "none", "pointerType": "mouse"})
}

fn mouse_button(kind: &str, x: f64, y: f64) -> Value {
    json!({"type": kind, "x": x, "y": y, "button": "left", "clickCount": 1, "pointerType": "mouse"})
}

fn mouse_wheel(x: f64, y: f64, delta_y: f64) -> Value {
    json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": delta_y})
}

/// Pointer state of one session: the random source, where the cursor is, when it last acted and
/// how long it rests on a target before pressing (drawn when the last path ended).
#[derive(Debug)]
pub(crate) struct Human {
    rng: Rng,
    cursor: Option<(f64, f64)>,
    last_input: Option<Instant>,
    pause: Duration,
}

impl Human {
    pub(crate) fn new() -> Self {
        Self {
            rng: Rng::from_env(),
            cursor: None,
            last_input: None,
            pause: Duration::ZERO,
        }
    }

    /// Chrome is gone, and its cursor with it.
    pub(crate) fn forget_cursor(&mut self) {
        self.cursor = None;
        self.last_input = None;
        self.pause = Duration::ZERO;
    }

    /// Where the cursor rests; the warm browser's state keeps it between calls.
    pub(crate) fn position(&self) -> Option<(f64, f64)> {
        self.cursor
    }

    /// A browser that stayed open still has its cursor where the last call left it.
    pub(crate) fn restore_cursor(&mut self, at: (f64, f64)) {
        self.cursor = Some(at);
    }
}

impl BrowserSession {
    /// Never held across an await.
    fn human(&self) -> MutexGuard<'_, Human> {
        self.human.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A fresh landing offset for a click.
    pub(crate) fn draw_landing(&self) -> (f64, f64) {
        draw_landing(&mut self.human().rng)
    }

    pub(crate) fn cursor_near(&self, x: f64, y: f64) -> bool {
        self.human()
            .cursor
            .is_some_and(|cursor| near(cursor, (x, y)))
    }

    /// The time a person takes to notice what the last action changed, counted from the last
    /// pointer event: it overlaps the wait for a menu to open instead of adding to it.
    pub(crate) async fn react(&self) {
        let wait = {
            let mut human = self.human();
            let draw = human.rng.millis(REACTION_MS);
            pause_left(draw, human.last_input.map(|at| at.elapsed()))
        };
        sleep(wait).await;
    }

    /// What is left of the pause the cursor makes on a target before the press, counted from its
    /// last event: a wait for a hover to settle already is that rest.
    pub(crate) fn rest_left(&self) -> Duration {
        let human = self.human();
        pause_left(human.pause, human.last_input.map(|at| at.elapsed()))
    }

    pub(crate) async fn rest(&self) {
        sleep(self.rest_left()).await;
    }

    fn touch(&self, cursor: Option<(f64, f64)>) {
        let mut human = self.human();
        if cursor.is_some() {
            human.cursor = cursor;
        }
        human.last_input = Some(Instant::now());
    }

    /// Moves the cursor to `(x, y)` from where it was along a slightly bent path (`glide_along`).
    pub(crate) async fn glide_to(&self, x: f64, y: f64) -> Result<(), String> {
        self.glide_along(x, y, BEND).await
    }

    /// Moves the cursor to `(x, y)` from where it was, one `mouseMoved` per step of a path bent by
    /// up to `bend` (0: straight, along a menu row). The round trip of each event counts toward its
    /// gap: under load the path still takes its planned time (never less than a gap between two
    /// events). Draws the rest that follows.
    pub(crate) async fn glide_along(&self, x: f64, y: f64, bend: f64) -> Result<(), String> {
        let cdp = self.cdp()?;
        let glide = {
            let mut human = self.human();
            let Human { rng, cursor, .. } = &mut *human;
            let from = cursor.unwrap_or_else(|| first_position((x, y), rng));
            plan_glide(from, (x, y), bend, rng)
        };
        let gap = glide.travel.div_f64(glide.points.len() as f64);
        for (index, (px, py)) in glide.points.iter().copied().enumerate() {
            let sent = Instant::now();
            cdp.call("Input.dispatchMouseEvent", mouse_moved(px, py))
                .await?;
            self.touch(Some((px, py)));
            if index + 1 < glide.points.len() {
                sleep(gap.saturating_sub(sent.elapsed())).await;
            }
        }
        let mut human = self.human();
        let pause = human.rng.millis(LANDING_PAUSE_MS);
        human.pause = pause;
        Ok(())
    }

    /// Press, hold and release at the cursor.
    pub(crate) async fn press_release(&self) -> Result<(), String> {
        let cdp = self.cdp()?;
        let (cursor, hold) = {
            let mut human = self.human();
            (human.cursor, human.rng.millis(HOLD_MS))
        };
        let (x, y) = cursor.ok_or_else(|| "the cursor has not moved yet".to_owned())?;
        cdp.call(
            "Input.dispatchMouseEvent",
            mouse_button("mousePressed", x, y),
        )
        .await?;
        sleep(hold).await;
        cdp.call(
            "Input.dispatchMouseEvent",
            mouse_button("mouseReleased", x, y),
        )
        .await?;
        self.touch(None);
        Ok(())
    }

    /// Glide, rest and press at a point with no hit test of its own (the accessibility fallback).
    pub(crate) async fn click_point(&self, x: f64, y: f64) -> Result<(), String> {
        self.glide_to(x, y).await?;
        self.rest().await;
        self.press_release().await
    }

    /// One wheel step over `wheel` (the cursor first glides there when it is elsewhere).
    pub(crate) async fn wheel_step(&self, wheel: &Wheel) -> Result<(), String> {
        let cdp = self.cdp()?;
        let over = self
            .human()
            .cursor
            .is_some_and(|cursor| wheel.holds(cursor));
        if !over {
            let (x, y) = wheel.middle(&mut self.human().rng);
            self.glide_to(x, y).await?;
        }
        let (cursor, delta, gap) = {
            let mut human = self.human();
            let delta = wheel_delta(&mut human.rng, wheel.down);
            (human.cursor, delta, human.rng.millis(WHEEL_GAP_MS))
        };
        let (x, y) = cursor.ok_or_else(|| "the cursor has not moved yet".to_owned())?;
        cdp.call("Input.dispatchMouseEvent", mouse_wheel(x, y, delta))
            .await?;
        self.touch(None);
        sleep(gap).await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
        (a.0 - b.0).hypot(a.1 - b.1)
    }

    #[test]
    fn splitmix64_matches_the_reference_sequence() {
        let mut rng = Rng::new(0);
        let drawn: Vec<u64> = (0..4).map(|_| rng.next_u64()).collect();
        assert_eq!(
            drawn,
            [
                0xe220_a839_7b1d_cdaf,
                0x6e78_9e6a_a1b9_65f4,
                0x06c4_5d18_8009_454f,
                0xf88b_b8a8_724c_81ec
            ]
        );
        let mut again = Rng::new(0);
        assert_eq!(again.next_u64(), drawn[0], "same seed, same run");
    }

    #[test]
    fn the_seed_comes_from_a_number_a_text_or_the_clock() {
        assert_eq!(seed_from(Some("42"), 7, 1), 42);
        assert_eq!(seed_from(Some(" 42 "), 7, 1), 42);
        assert_eq!(seed_from(Some("abc"), 7, 1), 0xe71f_a219_0541_574b);
        assert_eq!(seed_from(Some("abc"), 7, 1), fnv1a("abc"));
        assert_ne!(seed_from(Some("abd"), 7, 1), fnv1a("abc"));
        for unset in [None, Some(""), Some("   ")] {
            assert_eq!(seed_from(unset, 0b1100, 0b1010), 0b0110, "{unset:?}");
        }
    }

    #[test]
    fn draws_stay_inside_their_ranges() {
        let mut rng = Rng::new(7);
        for _ in 0..2000 {
            let unit = rng.unit();
            assert!((0.0..1.0).contains(&unit), "{unit}");
            let between = rng.between(-2.0, 3.0);
            assert!((-2.0..3.0).contains(&between), "{between}");
            let millis = rng.millis((30, 80)).as_millis();
            assert!((30..=80).contains(&millis), "{millis}");
        }
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..4000 {
            seen.insert(rng.millis((1, 3)).as_millis());
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(rng.millis((5, 5)), Duration::from_millis(5));
    }

    #[test]
    fn travel_time_follows_fitts_law_inside_its_bounds() {
        assert_eq!(travel_ms(0.0), 90.0, "short hops take the minimum");
        assert!((travel_ms(40.0) - 150.0).abs() < 1e-9, "60 + 90·log2(2)");
        assert!((travel_ms(120.0) - 240.0).abs() < 1e-9, "60 + 90·log2(4)");
        assert_eq!(travel_ms(5000.0), 320.0, "long ones the maximum");
        let mut last = 0.0;
        for distance in 0..2000 {
            let travel = travel_ms(f64::from(distance));
            assert!(travel >= last && (90.0..=320.0).contains(&travel));
            last = travel;
        }
    }

    #[test]
    fn a_glide_has_six_to_twenty_steps() {
        assert_eq!(move_count(90.0), 6);
        assert_eq!(move_count(0.0), 6);
        assert_eq!(move_count(200.0), 13);
        assert_eq!(move_count(320.0), 20);
        assert_eq!(move_count(10_000.0), 20);
    }

    #[test]
    fn smootherstep_eases_in_and_out() {
        assert_eq!(smootherstep(0.0), 0.0);
        assert_eq!(smootherstep(1.0), 1.0);
        assert!((smootherstep(0.5) - 0.5).abs() < 1e-12);
        assert_eq!(smootherstep(-3.0), 0.0);
        assert_eq!(smootherstep(3.0), 1.0);
        assert!(smootherstep(0.1) < 0.1 && smootherstep(0.9) > 0.9);
        let mut last = 0.0;
        for step in 0..=100 {
            let value = smootherstep(f64::from(step) / 100.0);
            assert!(value >= last);
            last = value;
        }
    }

    #[test]
    fn a_glide_ends_exactly_on_the_target_and_stays_near_the_line() {
        let mut rng = Rng::new(11);
        let pairs = [
            ((10.0, 10.0), (900.0, 500.0)),
            ((600.0, 300.0), (40.0, 700.0)),
            ((100.0, 100.0), (130.0, 108.0)),
            ((50.0, 50.0), (50.0, 50.0)),
        ];
        for ((from, to), bend) in pairs
            .into_iter()
            .flat_map(|pair| [(pair, BEND), (pair, 0.0)])
        {
            let glide = plan_glide(from, to, bend, &mut rng);
            assert!((6..=20).contains(&glide.points.len()), "{glide:?}");
            assert_eq!(*glide.points.last().unwrap(), to);
            let millis = glide.travel.as_secs_f64() * 1000.0;
            assert!((90.0..=320.0).contains(&millis), "{millis}");
            let length = distance(from, to);
            for point in &glide.points {
                // Off the line by up to half of `bend` of the distance at the middle (a Bézier
                // reaches half of its control offset), plus ±1 px of noise on each axis: a straight
                // glide (0) keeps to the line but for the noise.
                let off_line = if length > 0.0 {
                    ((to.0 - from.0) * (from.1 - point.1) - (from.0 - point.0) * (to.1 - from.1))
                        .abs()
                        / length
                } else {
                    distance(*point, from)
                };
                assert!(
                    off_line <= bend / 2.0 * length + 1.5,
                    "{point:?} {off_line}"
                );
            }
        }
    }

    #[test]
    fn a_glide_starts_slowly_and_noise_never_touches_the_end() {
        let mut rng = Rng::new(3);
        let from = (0.0, 0.0);
        let to = (600.0, 0.0);
        let glide = plan_glide(from, to, BEND, &mut rng);
        let first = distance(from, glide.points[0]);
        let middle = distance(
            glide.points[glide.points.len() / 2 - 1],
            glide.points[glide.points.len() / 2],
        );
        assert!(first < middle, "{first} vs {middle}");
        let other = plan_glide(from, to, BEND, &mut rng);
        assert_ne!(glide.points[0], other.points[0], "each glide is its own");
        assert_eq!(glide.points.last(), other.points.last());
    }

    #[test]
    fn a_seeded_run_repeats() {
        let run = |seed| {
            let mut rng = Rng::new(seed);
            (
                plan_glide((0.0, 0.0), (300.0, 200.0), BEND, &mut rng),
                draw_landing(&mut rng),
            )
        };
        assert_eq!(run(5), run(5));
        assert_ne!(run(5), run(6));
    }

    #[test]
    fn landings_stay_inside_the_central_half() {
        let mut rng = Rng::new(9);
        let mut spread = 0.0_f64;
        for _ in 0..1000 {
            let (fx, fy) = draw_landing(&mut rng);
            assert!(fx.abs() <= 0.25 && fy.abs() <= 0.25, "{fx} {fy}");
            spread = spread.max(fx.abs()).max(fy.abs());
        }
        assert!(spread > 0.2, "the offset really varies: {spread}");
    }

    #[test]
    fn a_pause_overlaps_the_time_since_the_last_input() {
        let draw = Duration::from_millis(250);
        assert_eq!(pause_left(draw, None), draw);
        assert_eq!(
            pause_left(draw, Some(Duration::from_millis(100))),
            Duration::from_millis(150)
        );
        assert_eq!(
            pause_left(draw, Some(Duration::from_millis(400))),
            Duration::ZERO
        );
    }

    #[test]
    fn wheel_steps_are_100_to_240_px_in_the_asked_direction() {
        let mut rng = Rng::new(1);
        let (mut low, mut high) = (f64::MAX, 0.0_f64);
        for _ in 0..2000 {
            let down = wheel_delta(&mut rng, true);
            let up = wheel_delta(&mut rng, false);
            assert!(
                (100.0..=240.0).contains(&down) && down.fract() == 0.0,
                "{down}"
            );
            assert!((-240.0..=-100.0).contains(&up), "{up}");
            (low, high) = (low.min(down), high.max(down));
        }
        assert!(low < 120.0 && high > 220.0, "{low}..{high}");
    }

    #[test]
    fn the_first_glide_starts_up_and_left_inside_the_window() {
        let mut rng = Rng::new(2);
        for _ in 0..500 {
            let (x, y) = first_position((800.0, 400.0), &mut rng);
            assert!(
                (440.0..=680.0).contains(&x) && (200.0..=340.0).contains(&y),
                "{x} {y}"
            );
            let (x, y) = first_position((30.0, 20.0), &mut rng);
            assert_eq!((x, y), (0.0, 0.0));
        }
    }

    #[test]
    fn near_means_within_a_pixel_and_a_half() {
        assert!(near((10.0, 10.0), (10.0, 10.0)));
        assert!(near((10.0, 10.0), (11.0, 10.9)));
        assert!(!near((10.0, 10.0), (12.0, 10.0)));
    }

    #[test]
    fn the_wheel_gives_up_when_it_stops_moving_the_target() {
        let mut state = WheelState::default();
        assert!(state.keep_turning((100.0, 500.0)));
        assert!(state.keep_turning((100.0, 400.0)), "it moved");
        assert!(state.keep_turning((100.0, 400.0)), "idle 1");
        assert!(state.keep_turning((100.0, 400.0)), "idle 2");
        assert!(state.keep_turning((100.0, 400.0)), "idle 3");
        assert!(!state.keep_turning((100.0, 400.0)), "idle 4: stuck");
        let mut state = WheelState::default();
        assert!(state.keep_turning((0.0, 100.0)));
        assert!(state.keep_turning((0.0, 100.0)));
        assert!(
            state.keep_turning((0.0, 99.0)),
            "moving again resets the count"
        );
        assert!(state.keep_turning((0.0, 99.0)));
    }

    #[test]
    fn the_wheel_gives_up_after_too_many_rounds() {
        let mut state = WheelState::default();
        for round in 1..=WHEEL_MAX_ROUNDS {
            assert!(state.keep_turning((0.0, f64::from(round))), "round {round}");
        }
        assert!(!state.keep_turning((0.0, 1000.0)));
    }

    #[test]
    fn turning_needs_a_wheel_and_a_target_that_still_moves() {
        let wheel = Wheel {
            left: 0.0,
            top: 100.0,
            right: 500.0,
            bottom: 500.0,
            down: true,
        };
        let mut state = WheelState::default();
        assert_eq!(state.turn(None, (0.0, 0.0)), None);
        assert_eq!(state.turn(Some(wheel), (0.0, 9.0)), Some(wheel));
        for _ in 0..WHEEL_IDLE_ROUNDS {
            state.turn(Some(wheel), (0.0, 9.0));
        }
        assert_eq!(state.turn(Some(wheel), (0.0, 9.0)), None);
    }

    #[test]
    fn a_wheel_box_holds_its_points_and_rests_in_the_middle_half() {
        let wheel = Wheel {
            left: 100.0,
            top: 200.0,
            right: 500.0,
            bottom: 600.0,
            down: false,
        };
        assert!(wheel.holds((100.0, 200.0)) && wheel.holds((300.0, 400.0)));
        assert!(!wheel.holds((99.0, 300.0)) && !wheel.holds((300.0, 601.0)));
        let mut rng = Rng::new(4);
        for _ in 0..500 {
            let (x, y) = wheel.middle(&mut rng);
            assert!(
                (200.0..=400.0).contains(&x) && (300.0..=500.0).contains(&y),
                "{x} {y}"
            );
        }
        let parsed: Wheel = serde_json::from_value(
            json!({"left": 1, "top": 2, "right": 3, "bottom": 4, "down": true}),
        )
        .unwrap();
        assert_eq!(parsed.right, 3.0);
        assert!(parsed.down);
    }

    #[test]
    fn events_carry_the_mouse_parameters_the_page_expects() {
        let moved = mouse_moved(1.5, 2.5);
        assert_eq!(moved["type"], "mouseMoved");
        assert_eq!(moved["button"], "none");
        assert_eq!(moved["pointerType"], "mouse");
        let pressed = mouse_button("mousePressed", 3.0, 4.0);
        assert_eq!(pressed["button"], "left");
        assert_eq!(pressed["clickCount"], 1);
        assert_eq!(
            (pressed["x"].as_f64(), pressed["y"].as_f64()),
            (Some(3.0), Some(4.0))
        );
        let wheel = mouse_wheel(5.0, 6.0, -120.0);
        assert_eq!(wheel["type"], "mouseWheel");
        assert_eq!(
            (wheel["deltaX"].as_f64(), wheel["deltaY"].as_f64()),
            (Some(0.0), Some(-120.0))
        );
    }

    #[test]
    fn the_cursor_is_forgotten_with_the_browser() {
        let mut human = Human {
            rng: Rng::new(1),
            cursor: Some((1.0, 2.0)),
            last_input: Some(Instant::now()),
            pause: Duration::from_millis(50),
        };
        human.forget_cursor();
        assert!(human.cursor.is_none() && human.last_input.is_none());
        assert_eq!(human.pause, Duration::ZERO);
    }

    #[test]
    fn the_cursor_comes_back_where_the_last_call_left_it() {
        let mut human = Human::new();
        assert_eq!(human.position(), None);
        human.restore_cursor((3.5, 9.0));
        assert_eq!(human.position(), Some((3.5, 9.0)));
        assert!(
            human.last_input.is_none(),
            "a restored cursor has not acted yet"
        );
    }
}
