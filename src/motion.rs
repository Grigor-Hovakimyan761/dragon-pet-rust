use crate::flight::Plan;
use crate::mist;
use crate::preferences::Roaming;
use crate::rest::{self, RestAction, WakeAction};
use crate::surfaces::{Rect, Surface, WindowId};

#[derive(Clone, Copy)]
pub struct BodyGeometry {
    pub width: f64,
    pub foot: f64,
}

#[derive(Clone, Copy)]
pub struct Terrain<'a> {
    pub surfaces: &'a [Surface],
    pub floor: f64,
    pub scale: f64,
}

#[derive(Clone, Copy)]
struct Support {
    id: WindowId,
    origin_left: f64,
    top: f64,
}

struct SettlingWindow {
    id: WindowId,
    top: f64,
    remaining: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug)]
pub enum Mode {
    Idle {
        remaining: f64,
    },
    Walking {
        remaining: f64,
    },
    Fire {
        elapsed: f64,
    },
    Bedtime {
        elapsed: f64,
    },
    Sleeping {
        elapsed: f64,
        remaining: f64,
    },
    Waking {
        elapsed: f64,
        then: WakeAction,
    },
    Held {
        cursor: Point,
        origin: Point,
        moved: bool,
        before: HeldFrom,
    },
    Descending {
        speed: f64,
    },
    Flying {
        elapsed: f64,
        plan: Plan,
    },
    Mist {
        elapsed: f64,
        plan: mist::Plan,
        cause: MistCause,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MistCause {
    Manual,
    Automatic,
}

#[derive(Clone, Copy, Debug)]
pub enum HeldFrom {
    Ground,
    Air,
    Fire { elapsed: f64 },
    Sleeping { elapsed: f64 },
    Waking { elapsed: f64 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReleaseReason {
    ButtonUp,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    Left,
    Right,
}

pub struct Motion {
    pub position: Point,
    pub mode: Mode,
    pub direction: Direction,
    support: Option<Support>,
    settling: Option<SettlingWindow>,
    rest_in: Option<f64>,
    mist_in: Option<f64>,
    roaming: Roaming,
}

impl Motion {
    pub fn new(position: Point) -> Self {
        Self {
            position,
            mode: Mode::Idle { remaining: 4.0 },
            direction: Direction::Left,
            support: None,
            settling: None,
            rest_in: None,
            mist_in: None,
            roaming: Roaming::Roam,
        }
    }

    pub fn grab(&mut self, cursor: Point) {
        let before = match self.mode {
            Mode::Idle { .. } | Mode::Walking { .. } | Mode::Bedtime { .. } => HeldFrom::Ground,
            Mode::Fire { elapsed } => HeldFrom::Fire { elapsed },
            Mode::Sleeping { elapsed, .. } => HeldFrom::Sleeping { elapsed },
            Mode::Waking { elapsed, .. } => HeldFrom::Waking { elapsed },
            Mode::Descending { .. } | Mode::Flying { .. } => HeldFrom::Air,
            Mode::Held { .. } | Mode::Mist { .. } => return,
        };
        self.settling = None;
        self.notify_interaction();
        self.mode = Mode::Held {
            cursor,
            origin: self.position,
            moved: false,
            before,
        };
    }

    pub fn drag(&mut self, now: Point, scale: f64) {
        if let Mode::Held {
            cursor,
            origin,
            moved,
            ..
        } = &mut self.mode
        {
            let dx = now.x - cursor.x;
            let dy = now.y - cursor.y;
            if *moved || dx.abs() + dy.abs() > 4.0 * scale {
                *moved = true;
                self.support = None;
                self.position = Point {
                    x: origin.x + dx,
                    y: origin.y + dy,
                };
            }
        }
    }

    pub fn release(&mut self, reason: ReleaseReason) {
        if let Mode::Held { moved, before, .. } = self.mode {
            self.mode = if reason == ReleaseReason::ButtonUp && !moved {
                match before {
                    HeldFrom::Ground => Mode::Fire { elapsed: 0.0 },
                    HeldFrom::Fire { elapsed } => Mode::Fire { elapsed },
                    HeldFrom::Sleeping { .. } => Mode::Waking {
                        elapsed: 0.0,
                        then: WakeAction::Fire,
                    },
                    HeldFrom::Waking { elapsed } => Mode::Waking {
                        elapsed,
                        then: WakeAction::Fire,
                    },
                    HeldFrom::Air => Mode::Descending { speed: 0.0 },
                }
            } else {
                Mode::Descending { speed: 0.0 }
            };
            if matches!(self.mode, Mode::Descending { .. }) {
                self.support = None;
            }
            self.notify_interaction();
        }
    }

    pub fn on_window(&self) -> bool {
        self.support.is_some() && !matches!(self.mode, Mode::Held { .. })
    }

    pub fn fire_elapsed(&self) -> Option<f64> {
        match self.mode {
            Mode::Fire { elapsed }
            | Mode::Held {
                moved: false,
                before: HeldFrom::Fire { elapsed },
                ..
            } => Some(elapsed),
            _ => None,
        }
    }

    pub fn sleep_elapsed(&self) -> Option<f64> {
        match self.mode {
            Mode::Sleeping { elapsed, .. }
            | Mode::Held {
                moved: false,
                before: HeldFrom::Sleeping { elapsed },
                ..
            } => Some(elapsed),
            _ => None,
        }
    }

    pub fn notify_interaction(&mut self) {
        self.rest_in = None;
        self.mist_in = None;
    }

    pub fn roaming(&self) -> Roaming {
        self.roaming
    }

    pub fn set_roaming(&mut self, roaming: Roaming) {
        self.roaming = roaming;
        self.notify_interaction();
        if roaming == Roaming::Stay
            && matches!(
                self.mode,
                Mode::Flying { .. }
                    | Mode::Mist {
                        cause: MistCause::Automatic,
                        ..
                    }
            )
        {
            self.cancel_flight();
        }
        match self.mode {
            Mode::Idle { .. } | Mode::Walking { .. } | Mode::Fire { .. } | Mode::Bedtime { .. } => {
                self.mode = if roaming == Roaming::Roam {
                    Mode::Walking { remaining: 6.0 }
                } else {
                    Mode::Idle { remaining: 5.0 }
                };
            }
            Mode::Sleeping { .. } => {
                self.mode = Mode::Waking {
                    elapsed: 0.0,
                    then: if roaming == Roaming::Roam {
                        WakeAction::Walk
                    } else {
                        WakeAction::Idle
                    },
                }
            }
            Mode::Waking { elapsed, .. } => {
                self.mode = Mode::Waking {
                    elapsed,
                    then: if roaming == Roaming::Roam {
                        WakeAction::Walk
                    } else {
                        WakeAction::Idle
                    },
                }
            }
            Mode::Descending { .. }
            | Mode::Flying { .. }
            | Mode::Mist { .. }
            | Mode::Held { .. } => {}
        }
    }

    pub fn can_resize(&self) -> bool {
        !matches!(
            self.mode,
            Mode::Flying { .. } | Mode::Mist { .. } | Mode::Held { .. }
        )
    }

    pub fn resize_body(&mut self, old: BodyGeometry, new: BodyGeometry, area: Rect) -> bool {
        if !self.can_resize() {
            return false;
        }
        let feet = self.position.y + old.foot;
        let center = self.position.x + old.width / 2.0;
        self.position.x =
            (center - new.width / 2.0).clamp(area.left, (area.right - new.width).max(area.left));
        self.position.y = (feet - new.foot).clamp(area.top, (area.bottom - new.foot).max(area.top));
        if (self.position.y + new.foot - feet).abs() > 0.01 {
            self.support = None;
            self.settling = None;
            self.mode = Mode::Descending { speed: 0.0 };
        } else if matches!(self.mode, Mode::Fire { .. } | Mode::Bedtime { .. }) {
            self.mode = Mode::Idle { remaining: 5.0 };
        }
        if matches!(self.mode, Mode::Descending { .. })
            && self.support.is_none()
            && (self.position.y + new.foot - area.bottom).abs() <= 0.5
        {
            self.position.y = area.bottom - new.foot;
            self.settling = None;
            self.mode = Mode::Idle { remaining: 5.0 };
        }
        self.notify_interaction();
        true
    }

    pub fn cancel_flight(&mut self) -> bool {
        if matches!(self.mode, Mode::Mist { .. }) {
            self.mode = Mode::Descending { speed: 0.0 };
            self.support = None;
            self.settling = None;
            return true;
        }
        if let Mode::Flying { plan, .. } = self.mode {
            self.mode = Mode::Descending { speed: 0.0 };
            self.support = None;
            self.settling = Some(SettlingWindow {
                id: plan.target.id,
                top: plan.target.top,
                remaining: 0.35,
            });
            return true;
        }
        false
    }

    pub fn update_flight(&mut self, body: BodyGeometry, area: Rect, targets: &[Surface]) {
        if let Mode::Flying { elapsed, plan } = self.mode {
            if !plan.available(targets, area) {
                self.cancel_flight();
                return;
            }
            let point = plan.position(elapsed);
            self.position = Point {
                x: point.x - body.width / 2.0,
                y: point.y - body.foot,
            };
            if elapsed >= plan.duration {
                self.support = Some(Support {
                    id: plan.target.id,
                    top: plan.target.top,
                    origin_left: plan.target.origin_left,
                });
                self.settling = None;
                self.mode = Mode::Idle { remaining: 10.0 };
            }
        }
    }

    pub fn can_fly_from_floor(&self, body: BodyGeometry, floor: f64) -> bool {
        self.roaming == Roaming::Roam
            && matches!(self.mode, Mode::Idle { .. } | Mode::Walking { .. })
            && self.on_floor(body, floor)
    }

    fn on_floor(&self, body: BodyGeometry, floor: f64) -> bool {
        self.support.is_none() && (self.position.y + body.foot - floor).abs() <= 0.5
    }

    pub fn can_mist(&self) -> bool {
        matches!(self.mode, Mode::Idle { .. } | Mode::Walking { .. })
    }

    pub fn automatic_mist_due(&self) -> bool {
        self.roaming == Roaming::Roam
            && self.can_mist()
            && self.mist_in.is_some_and(|remaining| remaining <= 0.0)
    }

    pub fn start_mist(
        &mut self,
        body: BodyGeometry,
        area: Rect,
        scale: f64,
        mouth_from_feet: Point,
        cause: MistCause,
    ) -> bool {
        if !self.can_mist()
            || (!self.on_window() && !self.on_floor(body, area.bottom))
            || (cause == MistCause::Automatic && !self.automatic_mist_due())
        {
            return false;
        }
        self.mist_in = None;
        let feet = Point {
            x: self.position.x + body.width / 2.0,
            y: self.position.y + body.foot,
        };
        let Some(plan) = mist::Plan::new(feet, area, body.width, body.foot, scale, mouth_from_feet)
        else {
            return false;
        };
        self.direction = plan.direction;
        self.support = None;
        self.settling = None;
        if cause == MistCause::Manual {
            self.notify_interaction();
        }
        self.mode = Mode::Mist {
            elapsed: 0.0,
            plan,
            cause,
        };
        true
    }

    pub fn mist_frame(&self) -> Option<mist::Frame> {
        if let Mode::Mist { elapsed, plan, .. } = self.mode {
            Some(plan.sample(elapsed))
        } else {
            None
        }
    }

    pub fn update_mist(&mut self, body: BodyGeometry) {
        if let Mode::Mist {
            elapsed,
            plan,
            cause,
        } = self.mode
        {
            let frame = plan.sample(elapsed);
            self.position = Point {
                x: frame.feet.x - body.width / 2.0,
                y: frame.feet.y - body.foot,
            };
            if elapsed >= mist::DURATION {
                self.mode = Mode::Idle { remaining: 5.0 };
                self.mist_in = None;
                if cause == MistCause::Manual {
                    self.notify_interaction();
                }
            }
        }
    }

    pub fn request_flight(
        &mut self,
        target: WindowId,
        body: BodyGeometry,
        area: Rect,
        scale: f64,
        targets: &[Surface],
    ) -> bool {
        if !self.can_fly_from_floor(body, area.bottom) {
            return false;
        }
        // A resize response consumes this attempt even without a suitable ledge;
        // an overdue ambient trip must not become an immediate mist fallback.
        self.mist_in = None;
        let start = Point {
            x: self.position.x + body.width / 2.0,
            y: self.position.y + body.foot,
        };
        let candidates: Vec<_> = targets.iter().filter(|s| s.id == target).copied().collect();
        if let Some(plan) = Plan::choose(start, area, body.width, scale, &candidates) {
            self.direction = if plan.target_x >= start.x {
                Direction::Right
            } else {
                Direction::Left
            };
            self.mode = Mode::Flying { elapsed: 0.0, plan };
            self.support = None;
            self.settling = None;
            return true;
        }
        false
    }

    pub fn rest_action(&self) -> Option<RestAction> {
        match self.mode {
            Mode::Idle { .. } | Mode::Walking { .. } => Some(RestAction::Sleep),
            Mode::Bedtime { .. } | Mode::Sleeping { .. } | Mode::Waking { .. } => {
                Some(RestAction::Wake)
            }
            _ => None,
        }
    }

    pub fn start_bedtime(&mut self) {
        if matches!(self.mode, Mode::Idle { .. } | Mode::Walking { .. }) {
            self.mode = Mode::Bedtime { elapsed: 0.0 };
            self.notify_interaction();
        }
    }

    pub fn wake(&mut self) {
        match self.mode {
            Mode::Bedtime { .. } => self.mode = Mode::Idle { remaining: 5.0 },
            Mode::Sleeping { .. } => {
                self.mode = Mode::Waking {
                    elapsed: 0.0,
                    then: WakeAction::Idle,
                }
            }
            Mode::Waking { elapsed, .. } => {
                self.mode = Mode::Waking {
                    elapsed,
                    then: WakeAction::Idle,
                }
            }
            _ => return,
        }
        self.notify_interaction();
    }

    pub fn step(&mut self, dt: f64, body: BodyGeometry, terrain: Terrain<'_>) {
        if matches!(
            self.mode,
            Mode::Held { .. } | Mode::Flying { .. } | Mode::Mist { .. }
        ) {
            return;
        }
        let feet = self.position.y + body.foot;
        let center = self.position.x + body.width / 2.0;
        if let Some(settling) = &mut self.settling {
            if let Some(surface) = terrain.surfaces.iter().find(|s| s.id == settling.id) {
                if (surface.top - settling.top).abs() > 0.01 {
                    settling.remaining = 0.35;
                }
                settling.top = surface.top;
            }
            settling.remaining -= dt;
            if settling.remaining <= 0.0 {
                self.settling = None;
            }
        }
        if let Some(support) = self.support {
            let found = terrain.surfaces.iter().find(|s| {
                let carried_center = center + s.origin_left - support.origin_left;
                s.id == support.id && carried_center >= s.left && carried_center <= s.right
            });
            if let Some(surface) = found {
                if (surface.top - support.top).abs() <= 0.01 {
                    self.position.x += surface.origin_left - support.origin_left;
                    self.position.y = surface.top - body.foot;
                    self.support = Some(Support {
                        id: surface.id,
                        origin_left: surface.origin_left,
                        top: surface.top,
                    });
                    return;
                }
                // A vertically moving ledge releases the pet. Wait until it
                // settles before allowing a new landing on that same window.
                self.settling = Some(SettlingWindow {
                    id: surface.id,
                    top: surface.top,
                    remaining: 0.35,
                });
            }
            self.support = None;
            self.mode = Mode::Descending { speed: 0.0 };
        } else if !matches!(self.mode, Mode::Descending { .. }) {
            if feet >= terrain.floor - 0.5 {
                self.position.y = terrain.floor - body.foot;
                return;
            }
            self.mode = Mode::Descending { speed: 0.0 };
        }
        let speed = match self.mode {
            Mode::Descending { speed } => {
                (speed + 320.0 * terrain.scale * dt).min(220.0 * terrain.scale)
            }
            _ => unreachable!("Only an unsupported, unheld body descends"),
        };
        let next_feet = feet + speed * dt;
        let hit = terrain
            .surfaces
            .iter()
            .filter(|s| {
                center >= s.left
                    && center <= s.right
                    && feet <= s.top + 0.5
                    && next_feet >= s.top
                    && s.top <= terrain.floor
            })
            .min_by(|a, b| a.top.total_cmp(&b.top));
        if let Some(surface) = hit {
            self.position.y = surface.top - body.foot;
            if self
                .settling
                .as_ref()
                .is_some_and(|settling| settling.id == surface.id)
            {
                // Settling delays attachment, not collision. Keep the flying
                // pose at contact rather than falling through a visible ledge.
                self.mode = Mode::Descending { speed: 0.0 };
            } else {
                self.support = Some(Support {
                    id: surface.id,
                    origin_left: surface.origin_left,
                    top: surface.top,
                });
                self.settling = None;
                self.mode = Mode::Idle { remaining: 4.0 };
            }
        } else if next_feet >= terrain.floor {
            self.position.y = terrain.floor - body.foot;
            self.settling = None;
            self.mode = Mode::Idle { remaining: 4.0 };
        } else {
            self.position.y = next_feet - body.foot;
            self.mode = Mode::Descending { speed };
        }
    }

    pub fn roam(
        &mut self,
        elapsed: f64,
        left: f64,
        right: f64,
        scale: f64,
        random: &mut fastrand::Rng,
    ) {
        if matches!(
            self.mode,
            Mode::Idle { .. }
                | Mode::Walking { .. }
                | Mode::Fire { .. }
                | Mode::Descending { .. }
                | Mode::Flying { .. }
                | Mode::Mist {
                    cause: MistCause::Automatic,
                    ..
                }
        ) {
            let until_rest = self
                .rest_in
                .get_or_insert_with(|| random.u32(90..181) as f64);
            *until_rest -= elapsed;
            if *until_rest <= 0.0 && matches!(self.mode, Mode::Idle { .. } | Mode::Walking { .. }) {
                self.start_bedtime();
                return;
            }
        }
        if self.roaming == Roaming::Roam
            && matches!(
                self.mode,
                Mode::Idle { .. }
                    | Mode::Walking { .. }
                    | Mode::Fire { .. }
                    | Mode::Descending { .. }
                    | Mode::Flying { .. }
            )
        {
            *self
                .mist_in
                .get_or_insert_with(|| random.u32(45..91) as f64) -= elapsed;
        }
        match &mut self.mode {
            Mode::Flying {
                elapsed: flying, ..
            }
            | Mode::Mist {
                elapsed: flying, ..
            } => {
                *flying += elapsed;
            }
            Mode::Bedtime {
                elapsed: routine_elapsed,
            } => {
                *routine_elapsed += elapsed;
                if *routine_elapsed >= rest::BEDTIME_DURATION {
                    self.mode = Mode::Sleeping {
                        elapsed: 0.0,
                        remaining: random.u32(30..61) as f64,
                    };
                }
            }
            Mode::Sleeping {
                elapsed: asleep,
                remaining,
            } => {
                *asleep += elapsed;
                *remaining -= elapsed;
                if *remaining <= 0.0 {
                    self.mode = Mode::Waking {
                        elapsed: 0.0,
                        then: WakeAction::Idle,
                    };
                }
            }
            Mode::Waking {
                elapsed: waking,
                then,
            } => {
                *waking += elapsed;
                if *waking >= rest::WAKE_DURATION {
                    self.mode = match then {
                        WakeAction::Idle => Mode::Idle { remaining: 5.0 },
                        WakeAction::Fire => Mode::Fire { elapsed: 0.0 },
                        WakeAction::Walk if self.roaming == Roaming::Roam => {
                            Mode::Walking { remaining: 6.0 }
                        }
                        WakeAction::Walk => Mode::Idle { remaining: 5.0 },
                    };
                    self.notify_interaction();
                }
            }
            Mode::Fire {
                elapsed: fire_elapsed,
            } => {
                *fire_elapsed += elapsed;
                if *fire_elapsed >= crate::fire::DURATION {
                    self.mode = Mode::Idle { remaining: 3.0 };
                }
            }
            Mode::Idle { remaining } => {
                if self.roaming == Roaming::Stay {
                    return;
                }
                *remaining -= elapsed;
                if *remaining <= 0.0 {
                    self.direction = if random.bool() {
                        Direction::Left
                    } else {
                        Direction::Right
                    };
                    self.mode = Mode::Walking {
                        remaining: random.u32(3..8) as f64,
                    };
                }
            }
            Mode::Walking { remaining } => {
                *remaining -= elapsed;
                if *remaining <= 0.0 {
                    self.mode = Mode::Idle {
                        remaining: random.u32(4..10) as f64,
                    };
                    return;
                }
                // A paused event loop must not teleport the pet on its next tick.
                let distance = 36.0 * scale * elapsed.min(0.05);
                let right = right.max(left);
                if self.position.x <= left {
                    self.direction = Direction::Right;
                }
                if self.position.x >= right {
                    self.direction = Direction::Left;
                }
                let delta = if self.direction == Direction::Left {
                    -distance
                } else {
                    distance
                };
                self.position.x = (self.position.x + delta).clamp(left, right);
                if self.position.x <= left {
                    self.direction = Direction::Right;
                }
                if self.position.x >= right {
                    self.direction = Direction::Left;
                }
            }
            Mode::Held { .. } | Mode::Descending { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POINT_BODY: BodyGeometry = BodyGeometry {
        width: 0.0,
        foot: 0.0,
    };
    const FLOOR: Terrain<'_> = Terrain {
        surfaces: &[],
        floor: 600.0,
        scale: 1.0,
    };

    const DRAGON: BodyGeometry = BodyGeometry {
        width: 190.0,
        foot: 160.0,
    };

    fn ledge(id: usize, left: f64, top: f64, right: f64) -> Surface {
        Surface {
            id: WindowId(id),
            left,
            top,
            right,
            origin_left: left,
        }
    }

    fn dropped(center: f64, feet: f64) -> Motion {
        let mut m = Motion::new(Point {
            x: center - DRAGON.width / 2.0,
            y: feet - DRAGON.foot,
        });
        m.grab(Point::default());
        m.release(ReleaseReason::Cancelled);
        m
    }

    fn advance(m: &mut Motion, surfaces: &[Surface], steps: usize) {
        for _ in 0..steps {
            m.step(
                0.016,
                DRAGON,
                Terrain {
                    surfaces,
                    floor: 800.0,
                    scale: 1.0,
                },
            );
        }
    }

    fn feet(m: &Motion) -> f64 {
        m.position.y + DRAGON.foot
    }

    const FLIGHT_AREA: Rect = Rect {
        left: 0.0,
        top: 0.0,
        right: 1920.0,
        bottom: 800.0,
    };

    fn ready_to_fly() -> Motion {
        let mut m = Motion::new(Point { x: 205.0, y: 640.0 });
        m.rest_in = Some(120.0);
        m
    }

    #[test]
    fn automatic_mist_has_a_fresh_cooldown_after_interaction_wake_and_failed_plans() {
        let mut m = ready_to_fly();
        let mut random = fastrand::Rng::with_seed(7);
        m.roam(0.0, 0.0, 1730.0, 1.0, &mut random);
        let delay = m.mist_in.unwrap();
        assert!((45.0..=90.0).contains(&delay));
        m.roam(delay - 0.01, 0.0, 1730.0, 1.0, &mut random);
        assert!(!m.automatic_mist_due());
        m.roam(0.02, 0.0, 1730.0, 1.0, &mut random);
        assert!(m.automatic_mist_due());
        let cramped = Rect {
            right: 300.0,
            ..FLIGHT_AREA
        };
        let position = m.position;
        assert!(!m.start_mist(DRAGON, cramped, 1.0, Point::default(), MistCause::Automatic));
        assert_eq!(m.position, position);
        m.roam(0.0, 0.0, 1730.0, 1.0, &mut random);
        assert!((45.0..=90.0).contains(&m.mist_in.unwrap()));

        for action in 0..4 {
            m.mist_in = Some(0.0);
            match action {
                0 => m.notify_interaction(),
                1 => {
                    m.grab(Point::default());
                    m.release(ReleaseReason::Cancelled);
                    advance(&mut m, &[], 1000);
                }
                2 => {
                    m.resize_body(DRAGON, DRAGON, FLIGHT_AREA);
                }
                _ => {
                    m.mode = Mode::Sleeping {
                        elapsed: 0.0,
                        remaining: 40.0,
                    };
                    m.wake();
                    m.roam(1.21, 0.0, 1730.0, 1.0, &mut random);
                }
            }
            assert!(!m.automatic_mist_due());
            m.roam(0.0, 0.0, 1730.0, 1.0, &mut random);
            assert!((45.0..=90.0).contains(&m.mist_in.unwrap()));
        }
    }

    #[test]
    fn automatic_mist_completes_all_phases_without_postponing_bedtime_or_restarting() {
        for perched in [false, true] {
            let mut m = ready_to_fly();
            if perched {
                m = dropped(300.0, 100.0);
                advance(&mut m, &[ledge(1, 100.0, 400.0, 600.0)], 1000);
                assert!(m.on_window());
            }
            m.rest_in = Some(2.0);
            m.mist_in = Some(0.0);
            assert!(m.start_mist(
                DRAGON,
                FLIGHT_AREA,
                1.0,
                Point::default(),
                MistCause::Automatic
            ));
            assert_eq!(m.rest_in, Some(2.0));
            let origin = m.position;
            let mut random = fastrand::Rng::with_seed(1);
            let mut phases = Vec::new();
            for _ in 0..139 {
                m.roam(0.05, 0.0, 1730.0, 1.0, &mut random);
                if let Some(frame) = m.mist_frame()
                    && phases.last() != Some(&frame.phase)
                {
                    phases.push(frame.phase);
                }
                assert!(!m.start_mist(
                    DRAGON,
                    FLIGHT_AREA,
                    1.0,
                    Point::default(),
                    MistCause::Automatic
                ));
                m.update_mist(DRAGON);
            }
            assert_eq!(
                phases,
                [
                    mist::Phase::Takeoff,
                    mist::Phase::Shot,
                    mist::Phase::Cloud,
                    mist::Phase::Enter,
                    mist::Phase::Vanish,
                    mist::Phase::Emerge,
                    mist::Phase::Land
                ]
            );
            assert!(matches!(m.mode, Mode::Idle { remaining: 5.0 }));
            assert_eq!(feet(&m), FLIGHT_AREA.bottom);
            assert!((m.position.x - origin.x).abs() > DRAGON.width);
            assert!(m.rest_in.unwrap() < 0.0);
            assert!(m.mist_frame().is_none());
            m.roam(0.01, 0.0, 1730.0, 1.0, &mut random);
            assert!(matches!(m.mode, Mode::Bedtime { elapsed: 0.0 }));
        }
    }

    #[test]
    fn stay_cancels_only_automatic_mist_even_while_invisible() {
        for cause in [MistCause::Automatic, MistCause::Manual] {
            for elapsed in [0.3, 1.5, 2.8, 3.5, 4.8, 6.5] {
                let mut m = ready_to_fly();
                m.mist_in = Some(0.0);
                assert!(m.start_mist(DRAGON, FLIGHT_AREA, 1.0, Point::default(), cause));
                let mut random = fastrand::Rng::with_seed(1);
                m.roam(elapsed, 0.0, 1730.0, 1.0, &mut random);
                m.update_mist(DRAGON);
                let position = m.position;
                m.set_roaming(Roaming::Stay);
                assert_eq!(m.position, position);
                if cause == MistCause::Automatic {
                    assert!(matches!(m.mode, Mode::Descending { .. }));
                    assert!(m.mist_frame().is_none());
                    advance(&mut m, &[], 1000);
                } else {
                    assert!(m.mist_frame().is_some());
                    m.roam(7.0, 0.0, 1730.0, 1.0, &mut random);
                    m.update_mist(DRAGON);
                }
                let landed = m.position;
                m.roam(40.0, 0.0, 1730.0, 1.0, &mut random);
                assert_eq!(m.position, landed);
                assert!(!m.automatic_mist_due());
                assert!(m.mist_in.is_none());
                assert!(m.can_mist(), "Stay keeps manual travel available");
            }
        }
    }

    #[test]
    fn overdue_mist_never_interrupts_busy_states_or_due_bedtime() {
        let mut random = fastrand::Rng::with_seed(1);
        for mode in [
            Mode::Fire { elapsed: 0.1 },
            Mode::Descending { speed: 0.0 },
            Mode::Bedtime { elapsed: 1.0 },
            Mode::Sleeping {
                elapsed: 0.0,
                remaining: 40.0,
            },
            Mode::Waking {
                elapsed: 0.1,
                then: WakeAction::Idle,
            },
        ] {
            let mut m = ready_to_fly();
            m.mode = mode;
            m.mist_in = Some(0.0);
            m.roam(0.01, 0.0, 1730.0, 1.0, &mut random);
            assert!(!m.start_mist(
                DRAGON,
                FLIGHT_AREA,
                1.0,
                Point::default(),
                MistCause::Automatic
            ));
        }
        let mut m = ready_to_fly();
        m.grab(Point::default());
        m.mist_in = Some(0.0);
        assert!(!m.start_mist(
            DRAGON,
            FLIGHT_AREA,
            1.0,
            Point::default(),
            MistCause::Automatic
        ));
        m.release(ReleaseReason::Cancelled);
        advance(&mut m, &[], 1000);
        m.rest_in = Some(0.0);
        m.mist_in = Some(0.0);
        m.roam(0.01, 0.0, 1730.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Bedtime { .. }));
        assert!(!m.automatic_mist_due());
    }

    #[test]
    fn stay_stops_roaming_and_window_flights_but_keeps_manual_fire_mist_and_gravity() {
        let mut m = ready_to_fly();
        let mut random = fastrand::Rng::with_seed(10);
        m.set_roaming(Roaming::Roam);
        m.roam(0.016, 0.0, 1730.0, 1.0, &mut random);
        m.set_roaming(Roaming::Stay);
        let position = m.position;
        m.roam(10.0, 0.0, 1730.0, 1.0, &mut random);
        assert_eq!(m.position, position);
        assert!(matches!(m.mode, Mode::Idle { .. }));
        assert!(!m.request_flight(
            WindowId(1),
            DRAGON,
            FLIGHT_AREA,
            1.0,
            &[ledge(1, 100.0, 400.0, 700.0)]
        ));
        m.grab(Point::default());
        m.release(ReleaseReason::ButtonUp);
        assert!(m.fire_elapsed().is_some());
        m.roam(1.5, 0.0, 1730.0, 1.0, &mut random);
        assert!(m.start_mist(
            DRAGON,
            FLIGHT_AREA,
            1.0,
            Point { x: -70.0, y: -35.0 },
            MistCause::Manual
        ));
        m.roam(mist::DURATION, 0.0, 1730.0, 1.0, &mut random);
        m.update_mist(DRAGON);
        assert!(matches!(m.mode, Mode::Idle { .. }));
        m.grab(Point::default());
        m.drag(Point { x: 0.0, y: -100.0 }, 1.0);
        m.release(ReleaseReason::ButtonUp);
        advance(&mut m, &[], 1000);
        assert_eq!(feet(&m), 800.0);
        assert_eq!(m.roaming(), Roaming::Stay);
        m.roam(10.0, 0.0, 1730.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Idle { .. }));
    }

    #[test]
    fn roam_and_stay_wake_in_reverse_then_follow_the_latest_choice() {
        let mut m = ready_to_fly();
        let mut random = fastrand::Rng::with_seed(11);
        m.mode = Mode::Sleeping {
            elapsed: 2.0,
            remaining: 40.0,
        };
        m.set_roaming(Roaming::Roam);
        m.roam(0.6, 0.0, 1730.0, 1.0, &mut random);
        assert!(matches!(
            m.mode,
            Mode::Waking {
                then: WakeAction::Walk,
                ..
            }
        ));
        m.set_roaming(Roaming::Stay);
        m.roam(0.61, 0.0, 1730.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Idle { .. }));
        m.roam(10.0, 0.0, 1730.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Idle { .. }));
        m.set_roaming(Roaming::Roam);
        assert!(matches!(m.mode, Mode::Walking { .. }));
        m.mode = Mode::Sleeping {
            elapsed: 2.0,
            remaining: 40.0,
        };
        m.set_roaming(Roaming::Roam);
        m.roam(1.21, 0.0, 1730.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Walking { .. }));
        m.set_roaming(Roaming::Stay);
        m.rest_in = Some(0.0);
        m.roam(0.016, 0.0, 1730.0, 1.0, &mut random);
        assert!(
            matches!(m.mode, Mode::Bedtime { .. }),
            "Stay still permits automatic rest"
        );
    }

    #[test]
    fn choosing_stay_mid_flight_glides_from_the_current_position() {
        let mut m = ready_to_fly();
        assert!(m.request_flight(
            WindowId(1),
            DRAGON,
            FLIGHT_AREA,
            1.0,
            &[ledge(1, 100.0, 400.0, 700.0)]
        ));
        m.roam(0.7, 0.0, 1730.0, 1.0, &mut fastrand::Rng::with_seed(12));
        m.update_flight(DRAGON, FLIGHT_AREA, &[ledge(1, 100.0, 400.0, 700.0)]);
        let position = m.position;
        m.set_roaming(Roaming::Stay);
        assert_eq!(m.position, position);
        assert!(matches!(m.mode, Mode::Descending { .. }));
        assert!(!m.can_fly_from_floor(DRAGON, 800.0));
    }

    #[test]
    fn resizing_preserves_perch_and_carry_or_releases_support_when_screen_bounds_require_it() {
        let window = ledge(1, 100.0, 400.0, 900.0);
        let mut m = dropped(300.0, 100.0);
        advance(&mut m, &[window], 1000);
        let center = m.position.x + 95.0;
        let large = BodyGeometry {
            width: 320.0,
            foot: 270.0,
        };
        assert!(m.resize_body(DRAGON, large, FLIGHT_AREA));
        assert_eq!(m.position.x + 160.0, center);
        assert_eq!(m.position.y + 270.0, 400.0);
        assert!(m.on_window());
        m.step(
            0.016,
            large,
            Terrain {
                surfaces: &[ledge(1, 150.0, 400.0, 950.0)],
                floor: 800.0,
                scale: 1.0,
            },
        );
        assert_eq!(m.position.x + 160.0, center + 50.0);
        assert!(m.resize_body(
            large,
            DRAGON,
            Rect {
                top: 300.0,
                ..FLIGHT_AREA
            }
        ));
        assert!(!m.on_window());
        assert!(matches!(m.mode, Mode::Descending { .. }));
        m.grab(Point::default());
        let position = m.position;
        assert!(!m.resize_body(DRAGON, large, FLIGHT_AREA));
        assert_eq!(m.position, position);
    }

    #[test]
    fn mist_starts_on_floor_or_supported_window_and_cannot_queue_other_actions() {
        let mut m = ready_to_fly();
        assert!(m.start_mist(
            DRAGON,
            FLIGHT_AREA,
            1.0,
            Point { x: -70.0, y: -35.0 },
            MistCause::Manual
        ));
        m.grab(Point::default());
        m.release(ReleaseReason::ButtonUp);
        m.start_bedtime();
        assert!(!m.start_mist(
            DRAGON,
            FLIGHT_AREA,
            1.0,
            Point { x: -70.0, y: -35.0 },
            MistCause::Manual
        ));
        assert!(!m.request_flight(WindowId(1), DRAGON, FLIGHT_AREA, 1.0, &[]));
        assert!(matches!(m.mode, Mode::Mist { .. }));
        m.roam(3.4, 0.0, 1730.0, 1.0, &mut fastrand::Rng::with_seed(1));
        m.update_mist(DRAGON);
        assert_eq!(m.mist_frame().unwrap().opacity, 0);
        let before = m.position;
        assert!(m.cancel_flight());
        assert_eq!(m.position, before);
        assert!(m.mist_frame().is_none());
        assert!(matches!(m.mode, Mode::Descending { .. }));
        assert!(m.fire_elapsed().is_none());
        advance(&mut m, &[], 1000);
        assert_eq!(feet(&m), 800.0);

        let mut perched = dropped(300.0, 100.0);
        advance(&mut perched, &[ledge(1, 100.0, 400.0, 700.0)], 1000);
        assert!(perched.on_window());
        assert!(perched.start_mist(
            DRAGON,
            FLIGHT_AREA,
            1.0,
            Point { x: -70.0, y: -35.0 },
            MistCause::Manual
        ));
        assert!(!perched.on_window());
        assert!(perched.rest_action().is_none());
        assert!(perched.fire_elapsed().is_none());
    }

    #[test]
    fn mist_requests_leave_busy_or_unsupported_states_unchanged() {
        for mode in [
            Mode::Fire { elapsed: 0.0 },
            Mode::Bedtime { elapsed: 0.0 },
            Mode::Sleeping {
                elapsed: 0.0,
                remaining: 40.0,
            },
            Mode::Waking {
                elapsed: 0.0,
                then: WakeAction::Idle,
            },
            Mode::Descending { speed: 0.0 },
        ] {
            let mut m = ready_to_fly();
            m.mode = mode;
            let before = std::mem::discriminant(&m.mode);
            assert!(!m.start_mist(
                DRAGON,
                FLIGHT_AREA,
                1.0,
                Point { x: -70.0, y: -35.0 },
                MistCause::Manual
            ));
            assert_eq!(std::mem::discriminant(&m.mode), before);
        }
        let mut m = ready_to_fly();
        m.position.y -= 100.0;
        assert!(!m.start_mist(
            DRAGON,
            FLIGHT_AREA,
            1.0,
            Point { x: -70.0, y: -35.0 },
            MistCause::Manual
        ));
        m.grab(Point::default());
        assert!(!m.start_mist(
            DRAGON,
            FLIGHT_AREA,
            1.0,
            Point { x: -70.0, y: -35.0 },
            MistCause::Manual
        ));
    }

    #[test]
    fn automatic_flight_lands_with_normal_window_support_and_preserves_rest_deadline() {
        let mut random = fastrand::Rng::with_seed(6);
        let mut m = ready_to_fly();
        let target = ledge(1, 100.0, 400.0, 700.0);
        assert!(m.request_flight(target.id, DRAGON, FLIGHT_AREA, 1.0, &[target]));
        let duration = match m.mode {
            Mode::Flying { elapsed: 0.0, plan } => plan.duration,
            _ => panic!("Did not take off"),
        };
        assert_eq!(m.rest_in, Some(120.0));
        for _ in 0..400 {
            m.roam(0.016, 0.0, 1730.0, 1.0, &mut random);
            m.update_flight(DRAGON, FLIGHT_AREA, &[target]);
            m.step(
                0.016,
                DRAGON,
                Terrain {
                    surfaces: &[target],
                    floor: 800.0,
                    scale: 1.0,
                },
            );
            if m.on_window() {
                break;
            }
        }
        assert!(matches!(m.mode, Mode::Idle { remaining: 10.0 }));
        assert_eq!(feet(&m), 400.0);
        assert!(m.on_window());
        assert!((m.rest_in.unwrap() - (120.0 - duration)).abs() < 0.02);
        let x = m.position.x;
        advance(&mut m, &[ledge(1, 150.0, 400.0, 750.0)], 1);
        assert_eq!(m.position.x, x + 50.0);
        assert_eq!(feet(&m), 400.0);
        m.roam(0.0, 0.0, 1730.0, 1.0, &mut random);
    }

    #[test]
    fn flight_requires_an_explicit_request_and_uses_only_that_window() {
        let mut m = ready_to_fly();
        let near = ledge(1, 100.0, 500.0, 700.0);
        let far = ledge(2, 1000.0, 300.0, 1800.0);
        let targets = [near, far];
        m.roam(80.0, 0.0, 1730.0, 1.0, &mut fastrand::Rng::with_seed(7));
        m.update_flight(DRAGON, FLIGHT_AREA, &targets);
        assert!(!matches!(m.mode, Mode::Flying { .. }));
        assert!(!m.request_flight(WindowId(99), DRAGON, FLIGHT_AREA, 1.0, &targets));
        let too_narrow = ledge(2, 1000.0, 300.0, 1100.0);
        assert!(!m.request_flight(far.id, DRAGON, FLIGHT_AREA, 1.0, &[near, too_narrow]));
        assert!(m.request_flight(far.id, DRAGON, FLIGHT_AREA, 1.0, &targets));
        let Mode::Flying { plan, .. } = m.mode else {
            panic!("Did not take off")
        };
        assert_eq!(plan.target.id, far.id);
    }
    #[test]
    fn target_changes_abort_at_the_current_position_into_a_slow_glide() {
        let target = ledge(1, 100.0, 400.0, 700.0);
        for targets in [
            vec![],
            vec![ledge(1, 120.0, 400.0, 720.0)],
            vec![Surface {
                top: 420.0,
                ..target
            }],
            vec![Surface {
                left: 400.0,
                ..target
            }],
            vec![Surface {
                right: 350.0,
                ..target
            }],
        ] {
            let mut m = ready_to_fly();
            assert!(m.request_flight(target.id, DRAGON, FLIGHT_AREA, 1.0, &[target]));
            m.roam(1.0, 0.0, 1730.0, 1.0, &mut fastrand::Rng::with_seed(8));
            m.update_flight(DRAGON, FLIGHT_AREA, &[target]);
            let last = m.position;
            m.update_flight(DRAGON, FLIGHT_AREA, &targets);
            assert!(matches!(m.mode, Mode::Descending { speed: 0.0 }));
            assert_eq!(m.position, last);
            advance(&mut m, &targets, 1);
            assert!(m.position.y >= last.y && m.position.y - last.y < 1.0);
            advance(&mut m, &targets, 1000);
            assert!(matches!(m.mode, Mode::Idle { .. }));
        }
    }

    #[test]
    fn a_target_lost_on_the_final_frame_cannot_receive_a_false_landing() {
        let target = ledge(1, 100.0, 400.0, 700.0);
        let mut m = ready_to_fly();
        assert!(m.request_flight(target.id, DRAGON, FLIGHT_AREA, 1.0, &[target]));
        let plan = match m.mode {
            Mode::Flying { plan, .. } => plan,
            _ => panic!("Did not take off"),
        };
        m.mode = Mode::Flying {
            elapsed: plan.duration * 0.9,
            plan,
        };
        m.update_flight(DRAGON, FLIGHT_AREA, &[target]);
        let before = m.position;
        m.mode = Mode::Flying {
            elapsed: plan.duration,
            plan,
        };
        m.update_flight(DRAGON, FLIGHT_AREA, &[]);
        assert_eq!(m.position, before);
        assert!(matches!(m.mode, Mode::Descending { .. }));
        assert!(!m.on_window());
    }

    #[test]
    fn flight_cannot_start_while_perched_resting_firing_held_or_already_airborne() {
        let target = ledge(1, 100.0, 400.0, 700.0);
        for mode in [
            Mode::Fire { elapsed: 0.0 },
            Mode::Bedtime { elapsed: 0.0 },
            Mode::Sleeping {
                elapsed: 0.0,
                remaining: 30.0,
            },
            Mode::Waking {
                elapsed: 0.0,
                then: WakeAction::Idle,
            },
            Mode::Descending { speed: 0.0 },
        ] {
            let mut m = ready_to_fly();
            m.mode = mode;
            assert!(!m.request_flight(target.id, DRAGON, FLIGHT_AREA, 1.0, &[target]));
            assert!(!matches!(m.mode, Mode::Flying { .. }));
        }
        let mut m = ready_to_fly();
        m.grab(Point::default());
        assert!(!m.request_flight(target.id, DRAGON, FLIGHT_AREA, 1.0, &[target]));
        assert!(matches!(m.mode, Mode::Held { .. }));
        let mut perched = dropped(300.0, 100.0);
        advance(&mut perched, &[target], 1000);
        assert!(!perched.request_flight(target.id, DRAGON, FLIGHT_AREA, 1.0, &[target]));
        assert!(perched.on_window());
        assert!(!matches!(perched.mode, Mode::Flying { .. }));
    }

    #[test]
    fn pickup_or_display_change_discards_the_plan_without_queuing_fire() {
        let target = ledge(1, 100.0, 400.0, 700.0);
        for pickup in [false, true] {
            let mut m = ready_to_fly();
            assert!(m.request_flight(target.id, DRAGON, FLIGHT_AREA, 1.0, &[target]));
            m.roam(0.7, 0.0, 1730.0, 1.0, &mut fastrand::Rng::with_seed(9));
            m.update_flight(DRAGON, FLIGHT_AREA, &[target]);
            if pickup {
                m.grab(Point::default());
                m.release(ReleaseReason::ButtonUp);
            } else {
                assert!(m.cancel_flight());
            }
            assert!(matches!(m.mode, Mode::Descending { .. }));
            assert!(m.fire_elapsed().is_none());
            advance(&mut m, &[], 1000);
            assert_eq!(feet(&m), 800.0);
            assert!(matches!(m.mode, Mode::Idle { .. }));
        }
    }

    #[test]
    fn due_bedtime_takes_priority_over_a_due_floor_flight() {
        let mut m = ready_to_fly();
        m.rest_in = Some(0.0);
        m.roam(0.016, 0.0, 1730.0, 1.0, &mut fastrand::Rng::with_seed(10));
        assert!(!m.request_flight(
            WindowId(1),
            DRAGON,
            FLIGHT_AREA,
            1.0,
            &[ledge(1, 100.0, 400.0, 700.0)]
        ));
        assert!(matches!(m.mode, Mode::Bedtime { .. }));
    }

    #[test]
    fn bedtime_sleep_and_reverse_wake_complete_without_relocating_the_pet() {
        let mut random = fastrand::Rng::with_seed(12);
        let mut m = Motion::new(Point { x: 100.0, y: 640.0 });
        m.start_bedtime();
        m.roam(4.69, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Bedtime { .. }));
        m.roam(0.02, 0.0, 1000.0, 1.0, &mut random);
        let remaining = match m.mode {
            Mode::Sleeping {
                elapsed: 0.0,
                remaining,
            } => remaining,
            _ => panic!("Did not finish lying down"),
        };
        assert!((30.0..=60.0).contains(&remaining));
        assert_eq!(m.sleep_elapsed(), Some(0.0));
        m.roam(remaining - 0.1, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Sleeping { .. }));
        m.roam(0.2, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Waking { .. }));
        m.roam(1.2, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Idle { remaining: 5.0 }));
        assert_eq!(m.position, Point { x: 100.0, y: 640.0 });
        m.roam(5.1, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Walking { .. }));
    }

    #[test]
    fn automatic_rest_is_delayed_by_interaction_and_waits_until_grounded() {
        let mut random = fastrand::Rng::with_seed(2);
        let mut m = Motion::new(Point { x: 100.0, y: 100.0 });
        m.roam(0.0, 0.0, 1000.0, 1.0, &mut random);
        assert!((90.0..=180.0).contains(&m.rest_in.unwrap()));
        m.rest_in = Some(0.01);
        m.notify_interaction();
        m.roam(0.1, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Idle { .. }));
        assert!(m.rest_in.unwrap() > 89.0);
        m.rest_in = Some(0.0);
        m.mode = Mode::Descending { speed: 0.0 };
        m.roam(1.0, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Descending { .. }));
        advance(&mut m, &[], 1000);
        m.roam(0.01, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Bedtime { elapsed: 0.0 }));
        m.mode = Mode::Fire { elapsed: 0.0 };
        m.rest_in = Some(0.0);
        m.roam(0.5, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Fire { .. }));
        m.roam(1.0, 0.0, 1000.0, 1.0, &mut random);
        m.roam(0.01, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Bedtime { .. }));
    }

    #[test]
    fn clicking_sleep_wakes_before_fire_but_dragging_cancels_the_routine() {
        let mut random = fastrand::Rng::with_seed(3);
        let mut m = Motion::new(Point { x: 100.0, y: 640.0 });
        m.mode = Mode::Sleeping {
            elapsed: 2.4,
            remaining: 35.0,
        };
        m.grab(Point::default());
        assert_eq!(m.sleep_elapsed(), Some(2.4));
        m.release(ReleaseReason::ButtonUp);
        assert!(matches!(
            m.mode,
            Mode::Waking {
                elapsed: 0.0,
                then: WakeAction::Fire
            }
        ));
        assert!(m.fire_elapsed().is_none());
        m.roam(1.19, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Waking { .. }));
        m.roam(0.02, 0.0, 1000.0, 1.0, &mut random);
        assert_eq!(m.fire_elapsed(), Some(0.0));
        m.mode = Mode::Sleeping {
            elapsed: 2.4,
            remaining: 35.0,
        };
        m.grab(Point::default());
        m.drag(Point { x: 10.0, y: 0.0 }, 1.0);
        assert!(m.sleep_elapsed().is_none());
        m.release(ReleaseReason::ButtonUp);
        assert!(matches!(m.mode, Mode::Descending { .. }));
        advance(&mut m, &[], 1000);
        assert!(matches!(m.mode, Mode::Idle { .. }));
        assert!(m.rest_in.is_none());
    }

    #[test]
    fn manual_wake_and_routine_menu_do_not_restart_or_queue_unwanted_fire() {
        let mut random = fastrand::Rng::with_seed(4);
        let mut m = Motion::new(Point { x: 100.0, y: 640.0 });
        assert!(matches!(m.rest_action(), Some(RestAction::Sleep)));
        m.mode = Mode::Sleeping {
            elapsed: 1.0,
            remaining: 50.0,
        };
        assert!(matches!(m.rest_action(), Some(RestAction::Wake)));
        m.wake();
        m.roam(1.2, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Idle { remaining: 5.0 }));
        m.start_bedtime();
        m.wake();
        assert!(matches!(m.mode, Mode::Idle { .. }));
        m.mode = Mode::Waking {
            elapsed: 0.8,
            then: WakeAction::Idle,
        };
        m.grab(Point::default());
        m.release(ReleaseReason::ButtonUp);
        assert!(matches!(
            m.mode,
            Mode::Waking {
                elapsed: 0.8,
                then: WakeAction::Fire
            }
        ));
        m.mode = Mode::Descending { speed: 0.0 };
        m.start_bedtime();
        assert!(m.rest_action().is_none());
        assert!(matches!(m.mode, Mode::Descending { .. }));
    }

    #[test]
    fn every_rest_phase_keeps_horizontal_support_and_cancels_on_support_loss() {
        for mode in [
            Mode::Bedtime { elapsed: 3.0 },
            Mode::Sleeping {
                elapsed: 2.4,
                remaining: 35.0,
            },
            Mode::Waking {
                elapsed: 0.5,
                then: WakeAction::Fire,
            },
        ] {
            let mut m = dropped(300.0, 100.0);
            advance(&mut m, &[ledge(1, 100.0, 400.0, 600.0)], 1000);
            m.mode = mode;
            advance(&mut m, &[ledge(1, 150.0, 400.0, 650.0)], 1);
            assert_eq!(m.position.x + DRAGON.width / 2.0, 350.0);
            assert_eq!(feet(&m), 400.0);
            advance(&mut m, &[], 1);
            assert!(matches!(m.mode, Mode::Descending { .. }));
            assert!(m.sleep_elapsed().is_none());
            assert!(m.fire_elapsed().is_none());
            advance(&mut m, &[], 1000);
            assert!(matches!(m.mode, Mode::Idle { .. }));
        }
    }

    #[test]
    fn a_click_fires_once_then_rests_without_moving_or_restarting_on_capture_cleanup() {
        let mut m = Motion::new(Point { x: 100.0, y: 640.0 });
        let mut random = fastrand::Rng::with_seed(1);
        m.grab(Point { x: 120.0, y: 700.0 });
        m.drag(Point { x: 122.0, y: 701.0 }, 1.0);
        m.release(ReleaseReason::ButtonUp);
        assert_eq!(m.fire_elapsed(), Some(0.0));
        m.release(ReleaseReason::Cancelled);
        assert_eq!(m.fire_elapsed(), Some(0.0));
        m.roam(0.7, 0.0, 1000.0, 1.0, &mut random);
        assert_eq!(m.position.x, 100.0);
        m.grab(Point::default());
        m.release(ReleaseReason::ButtonUp);
        assert_eq!(m.fire_elapsed(), Some(0.7));
        m.roam(0.8, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Idle { remaining: 3.0 }));
        assert!(m.fire_elapsed().is_none());
        m.roam(3.1, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Walking { .. }));
    }

    #[test]
    fn dragging_cancelling_or_clicking_in_the_air_never_starts_fire() {
        for (reason, moved, airborne) in [
            (ReleaseReason::ButtonUp, true, false),
            (ReleaseReason::Cancelled, false, false),
            (ReleaseReason::ButtonUp, false, true),
        ] {
            let mut m = Motion::new(Point { x: 100.0, y: 100.0 });
            if airborne {
                m.mode = Mode::Descending { speed: 100.0 };
            }
            m.grab(Point::default());
            if moved {
                m.drag(Point { x: 5.0, y: 0.0 }, 1.0);
            }
            m.release(reason);
            assert!(matches!(m.mode, Mode::Descending { .. }));
            assert!(m.fire_elapsed().is_none());
        }
        let mut m = Motion::new(Point { x: 100.0, y: 640.0 });
        m.grab(Point::default());
        m.release(ReleaseReason::ButtonUp);
        m.grab(Point::default());
        m.drag(Point { x: 20.0, y: 20.0 }, 1.0);
        assert!(
            m.fire_elapsed().is_none(),
            "Dragging must clear the visible fire"
        );
        m.release(ReleaseReason::ButtonUp);
        assert!(m.fire_elapsed().is_none());
    }

    #[test]
    fn fire_preserves_window_support_but_stops_if_the_window_drops_or_disappears() {
        for changed in [vec![], vec![ledge(1, 100.0, 410.0, 600.0)]] {
            let mut m = dropped(300.0, 100.0);
            let ledge = ledge(1, 100.0, 400.0, 600.0);
            advance(&mut m, &[ledge], 1000);
            m.grab(Point::default());
            m.release(ReleaseReason::ButtonUp);
            assert!(m.on_window());
            assert!(m.fire_elapsed().is_some());
            let moved = Surface {
                left: 150.0,
                right: 650.0,
                origin_left: 150.0,
                ..ledge
            };
            advance(&mut m, &[moved], 1);
            assert_eq!(m.position.x + DRAGON.width / 2.0, 350.0);
            assert_eq!(feet(&m), 400.0);
            assert!(m.fire_elapsed().is_some());
            advance(&mut m, &changed, 1);
            assert!(matches!(m.mode, Mode::Descending { .. }));
            assert!(m.fire_elapsed().is_none());
        }
    }

    #[test]
    fn descending_lands_on_the_nearest_top_without_snapping_up_or_sideways() {
        let surfaces = [ledge(2, 100.0, 600.0, 600.0), ledge(1, 100.0, 400.0, 600.0)];
        let mut m = dropped(300.0, 100.0);
        advance(&mut m, &surfaces, 1000);
        assert_eq!(feet(&m), 400.0);
        assert!(m.on_window());
        let mut below = dropped(300.0, 450.0);
        advance(&mut below, &surfaces, 1000);
        assert_eq!(feet(&below), 600.0);
        let mut beside = dropped(700.0, 100.0);
        advance(&mut beside, &surfaces, 1000);
        assert_eq!(feet(&beside), 800.0);
        assert!(!beside.on_window());
        // A window restored above a floor-standing pet cannot pull it upward.
        advance(&mut beside, &[ledge(3, 0.0, 500.0, 900.0)], 1);
        assert_eq!(feet(&beside), 800.0);
    }

    #[test]
    fn horizontal_window_motion_carries_but_occlusion_changes_do_not() {
        let mut m = dropped(300.0, 100.0);
        advance(&mut m, &[ledge(1, 100.0, 400.0, 600.0)], 1000);
        let moved = ledge(1, 150.0, 400.0, 650.0);
        advance(&mut m, &[moved], 1);
        assert_eq!(m.position.x + DRAGON.width / 2.0, 350.0);
        assert_eq!(feet(&m), 400.0);
        let clipped = Surface {
            left: 250.0,
            ..moved
        };
        advance(&mut m, &[clipped], 1);
        assert_eq!(m.position.x + DRAGON.width / 2.0, 350.0);
        assert!(m.on_window());
        let covered = Surface {
            left: 500.0,
            ..moved
        };
        advance(&mut m, &[covered], 1);
        assert!(!m.on_window());
        assert!(feet(&m) > 400.0 && feet(&m) < 401.0);
        advance(&mut m, &[], 1000);
        assert_eq!(feet(&m), 800.0);
    }

    #[test]
    fn vertical_moves_release_into_slow_descent_even_at_fractional_dpi() {
        for top in [350.0, 430.0, 400.25] {
            let mut m = dropped(300.0, 100.0);
            advance(&mut m, &[ledge(1, 100.0, 400.0, 600.0)], 1000);
            advance(&mut m, &[ledge(1, 100.0, top, 600.0)], 1);
            assert!(matches!(m.mode, Mode::Descending { .. }));
            assert!(!m.on_window());
            assert!(feet(&m) > 400.0 && feet(&m) < 401.0);
        }
        let mut m = dropped(300.0, 100.0);
        advance(&mut m, &[ledge(1, 100.0, 400.0, 600.0)], 1000);
        for offset in 1..=30 {
            advance(
                &mut m,
                &[ledge(1, 100.0, 400.0 + offset as f64 * 2.0, 600.0)],
                1,
            );
            assert!(!m.on_window(), "Reattached while support was moving");
        }
    }

    #[test]
    fn removed_or_resized_support_falls_to_the_next_ledge_or_floor() {
        for surviving in [
            vec![],
            vec![ledge(1, 100.0, 400.0, 200.0)],
            vec![ledge(2, 100.0, 600.0, 600.0)],
        ] {
            let mut m = dropped(300.0, 100.0);
            advance(&mut m, &[ledge(1, 100.0, 400.0, 600.0)], 1000);
            advance(&mut m, &surviving, 1);
            assert!(!m.on_window());
            assert!(matches!(m.mode, Mode::Descending { .. }));
            advance(&mut m, &surviving, 1000);
            let expected = if surviving.iter().any(|s| s.id == WindowId(2)) {
                600.0
            } else {
                800.0
            };
            assert_eq!(feet(&m), expected);
        }
    }

    #[test]
    fn a_settled_former_window_can_be_landed_on_again() {
        let mut m = dropped(300.0, 100.0);
        advance(&mut m, &[ledge(1, 100.0, 400.0, 600.0)], 1000);
        let lowered = ledge(1, 100.0, 600.0, 600.0);
        advance(&mut m, &[lowered], 1);
        assert!(!m.on_window());
        advance(&mut m, &[lowered], 1000);
        assert_eq!(feet(&m), 600.0);
        assert!(m.on_window());
    }

    #[test]
    fn slightly_lowered_window_is_not_fallen_through_while_settling() {
        for drop in [0.25, 1.0, 5.0, 10.0, 20.0, 40.0, 200.0] {
            let mut m = dropped(300.0, 100.0);
            advance(&mut m, &[ledge(1, 100.0, 400.0, 600.0)], 1000);
            let lowered = ledge(1, 100.0, 400.0 + drop, 600.0);
            advance(&mut m, &[lowered], 1);
            assert!(!m.on_window(), "Vertical movement must start a glide");
            advance(&mut m, &[lowered], 1000);
            assert_eq!(
                feet(&m),
                lowered.top,
                "Missed the window after lowering it by {drop} px"
            );
            assert!(m.on_window());
        }
    }

    #[test]
    fn a_dragged_window_still_catches_the_pet_when_motion_stops() {
        let mut m = dropped(300.0, 100.0);
        advance(&mut m, &[ledge(1, 100.0, 400.0, 600.0)], 1000);
        let mut moving = ledge(1, 100.0, 400.0, 600.0);
        // Match the native cache: a new position roughly every 100 ms.
        for _ in 0..20 {
            moving.top += 10.0;
            for _ in 0..7 {
                let previous = feet(&m);
                advance(&mut m, &[moving], 1);
                assert!(!m.on_window(), "Must not attach while the window is moving");
                assert!(feet(&m) >= previous, "Must not pull the pet upward");
                assert!(
                    feet(&m) - previous <= 220.0 * 0.016 + 0.0001,
                    "Must not carry vertically faster than a glide"
                );
                assert!(feet(&m) <= moving.top, "Must not pass through the window");
            }
        }
        advance(&mut m, &[moving], 1000);
        assert_eq!(feet(&m), moving.top);
        assert!(m.on_window());
    }

    #[test]
    fn contact_during_settling_cannot_leave_a_ghost_or_pull_upward() {
        for remaining in [
            vec![],
            vec![ledge(1, 100.0, 350.0, 600.0)],
            vec![ledge(2, 100.0, 600.0, 600.0)],
        ] {
            let mut m = dropped(300.0, 100.0);
            advance(&mut m, &[ledge(1, 100.0, 400.0, 600.0)], 1000);
            advance(&mut m, &[ledge(1, 100.0, 400.25, 600.0)], 10);
            assert_eq!(feet(&m), 400.25);
            assert!(!m.on_window());
            advance(&mut m, &remaining, 1);
            assert!(feet(&m) > 400.25);
            advance(&mut m, &remaining, 1000);
            let expected = if remaining.iter().any(|s| s.id == WindowId(2)) {
                600.0
            } else {
                800.0
            };
            assert_eq!(feet(&m), expected);
        }
    }

    #[test]
    fn walking_off_a_window_starts_descent_and_pickup_clears_support() {
        let mut m = dropped(599.0, 100.0);
        let surface = ledge(1, 100.0, 400.0, 600.0);
        advance(&mut m, &[surface], 1000);
        m.mode = Mode::Walking { remaining: 7.0 };
        m.direction = Direction::Right;
        m.roam(0.05, 0.0, 1000.0, 1.0, &mut fastrand::Rng::with_seed(3));
        advance(&mut m, &[surface], 1);
        assert!(matches!(m.mode, Mode::Descending { .. }));
        assert!(feet(&m) > 400.0);
        let mut perched = dropped(300.0, 100.0);
        advance(&mut perched, &[surface], 1000);
        perched.grab(Point { x: 300.0, y: 300.0 });
        assert!(!perched.on_window());
        let held = perched.position;
        advance(&mut perched, &[], 60);
        assert_eq!(perched.position, held);
        perched.release(ReleaseReason::Cancelled);
        advance(&mut perched, &[], 1000);
        assert_eq!(feet(&perched), 800.0);
    }

    #[test]
    fn a_long_tick_cannot_tunnel_through_the_nearest_window_top() {
        let mut m = dropped(300.0, 380.0);
        m.mode = Mode::Descending { speed: 1500.0 };
        m.step(
            0.3,
            DRAGON,
            Terrain {
                surfaces: &[ledge(2, 100.0, 600.0, 600.0), ledge(1, 100.0, 400.0, 600.0)],
                floor: 800.0,
                scale: 1.0,
            },
        );
        assert_eq!(feet(&m), 400.0);
        assert!(m.on_window());
    }

    #[test]
    fn drag_threshold_and_release_prevent_stuck_or_suspended_dragon() {
        let mut m = Motion::new(Point { x: 50.0, y: 80.0 });
        m.grab(Point { x: 60.0, y: 90.0 });
        m.drag(Point { x: 62.0, y: 91.0 }, 1.0);
        assert_eq!(m.position, Point { x: 50.0, y: 80.0 });
        m.drag(
            Point {
                x: -100.0,
                y: -100.0,
            },
            1.0,
        );
        assert_eq!(
            m.position,
            Point {
                x: -110.0,
                y: -110.0
            }
        );
        m.release(ReleaseReason::Cancelled);
        m.drag(Point { x: 900.0, y: 900.0 }, 1.0);
        assert_eq!(m.position.x, -110.0);
        let start = m.position.y;
        m.step(0.016, POINT_BODY, FLOOR);
        assert!(m.position.y > start && m.position.y < start + 1.0);
        for _ in 0..1000 {
            m.step(0.016, POINT_BODY, FLOOR);
        }
        assert_eq!(m.position.y, 600.0);
        assert!(matches!(m.mode, Mode::Idle { .. }));
        m.release(ReleaseReason::Cancelled);
        assert!(matches!(m.mode, Mode::Idle { .. }));
    }

    #[test]
    fn walking_has_reference_speed_turns_at_both_edges_and_keeps_floor_height() {
        for scale in [1.0, 1.5, 2.0] {
            let mut random = fastrand::Rng::with_seed(42);
            let mut m = Motion::new(Point {
                x: -500.0 * scale,
                y: 600.0 * scale,
            });
            m.mode = Mode::Walking { remaining: 7.0 };
            m.direction = Direction::Right;
            for _ in 0..100 {
                m.roam(0.01, -1000.0 * scale, 0.0, scale, &mut random);
            }
            assert!((m.position.x - (-464.0 * scale)).abs() < 0.0001);
            assert_eq!(m.position.y, 600.0 * scale);
            for (x, direction, expected) in [
                (0.0, Direction::Right, Direction::Left),
                (-1000.0 * scale, Direction::Left, Direction::Right),
            ] {
                m.position.x = x;
                m.direction = direction;
                m.roam(0.016, -1000.0 * scale, 0.0, scale, &mut random);
                assert_eq!(m.direction, expected);
                assert!((-1000.0 * scale..=0.0).contains(&m.position.x));
            }
        }
    }

    #[test]
    fn idle_walk_pause_and_grab_release_form_a_complete_cycle() {
        let mut random = fastrand::Rng::with_seed(7);
        let mut m = Motion::new(Point { x: 100.0, y: 600.0 });
        m.roam(3.9, 0.0, 1000.0, 1.0, &mut random);
        assert_eq!(m.position.x, 100.0);
        assert!(matches!(m.mode, Mode::Idle { .. }));
        m.roam(0.2, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Walking { remaining } if (3.0..8.0).contains(&remaining)));
        m.roam(8.0, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Idle { remaining } if (4.0..10.0).contains(&remaining)));
        m.roam(10.0, 0.0, 1000.0, 1.0, &mut random);
        m.grab(Point { x: 120.0, y: 620.0 });
        let held = m.position;
        m.roam(10.0, 0.0, 1000.0, 1.0, &mut random);
        assert_eq!(m.position, held);
        m.drag(Point { x: 220.0, y: 120.0 }, 1.0);
        m.release(ReleaseReason::Cancelled);
        let released = m.position;
        m.roam(10.0, 0.0, 1000.0, 1.0, &mut random);
        assert_eq!(m.position, released);
        for _ in 0..1000 {
            m.step(0.016, POINT_BODY, FLOOR);
        }
        assert!(matches!(m.mode, Mode::Idle { .. }));
        m.roam(4.1, 0.0, 1000.0, 1.0, &mut random);
        assert!(matches!(m.mode, Mode::Walking { .. }));
    }
}
