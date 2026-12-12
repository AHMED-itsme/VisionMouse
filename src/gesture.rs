use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug)]
pub struct Signals {
    pub nose: [f32; 2],
    pub eyes: [f32; 2],
    pub mouth: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    Move(f32, f32),
    Click,
    RightClick,
    Scroll(i32),
    Pause,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mouth_pause: bool,
    pub speed: f32,
    pub smoothing: f32,
    pub eye: f32,
    pub mouth: f32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            mouth_pause: true,
            speed: 1.,
            smoothing: 0.35,
            eye: 0.19,
            mouth: 0.28,
        }
    }
}
#[derive(Default)]
pub struct Gestures {
    closed: Option<f64>,
    last_blink: Option<f64>,
    right_sent: bool,
    mouth_open: bool,
    last_scroll: Option<f64>,
    last_frame: Option<f64>,
    velocity: [f32; 2],
}
impl Gestures {
    pub fn clear_eye_history(&mut self) {
        self.closed = None;
        self.last_blink = None;
        self.right_sent = false;
        self.velocity = [0.; 2];
        self.last_frame = None;
    }
    pub fn update(&mut self, s: Signals, center: [f32; 2], cfg: Settings, now: f64) -> Vec<Event> {
        let dt = self
            .last_frame
            .replace(now)
            .map_or(0., |t| (now - t).clamp(0., 0.08)) as f32;
        let mut events = Vec::new();
        if s.mouth > cfg.mouth && !self.mouth_open {
            self.mouth_open = true;
            if cfg.mouth_pause {
                return vec![Event::Pause];
            }
        }
        if s.mouth < cfg.mouth * 0.72 {
            self.mouth_open = false;
        }
        let [left, right] = s.eyes.map(|gap| gap < cfg.eye);
        if left && right {
            let since = *self.closed.get_or_insert(now);
            if now - since >= 0.8 && !self.right_sent {
                events.push(Event::RightClick);
                self.right_sent = true;
                self.last_blink = None;
            }
            self.velocity = [0.; 2];
            return events;
        }
        if let Some(since) = self.closed.take() {
            if now - since < 0.4 && !self.right_sent {
                if self.last_blink.is_some_and(|t| now - t < 0.5) {
                    events.push(Event::Click);
                    self.last_blink = None;
                } else {
                    self.last_blink = Some(now);
                }
            }
            self.right_sent = false;
        }
        if (left && s.eyes[1] > cfg.eye * 1.25) || (right && s.eyes[0] > cfg.eye * 1.25) {
            if self.last_scroll.is_none_or(|t| now - t >= 0.14) {
                events.push(Event::Scroll(if left { 120 } else { -120 }));
                self.last_scroll = Some(now);
            }
            self.velocity = [0.; 2];
            return events;
        }
        let dx = s.nose[0] - center[0];
        let dy = s.nose[1] - center[1];
        let dist = dx.hypot(dy);
        if dist < 0.025 {
            self.velocity = [0.; 2];
            return events;
        }
        let speed = ((dist - 0.025).powi(2) * 140000. * cfg.speed).min(2200.);
        let alpha = 1. - (1. - cfg.smoothing).powf(dt * 30.);
        for (v, d) in self.velocity.iter_mut().zip([dx, dy]) {
            *v += (speed * d / dist - *v) * alpha;
        }
        events.push(Event::Move(self.velocity[0] * dt, self.velocity[1] * dt));
        events
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn frame(g: &mut Gestures, t: f64, eyes: f32) -> Vec<Event> {
        g.update(
            Signals {
                nose: [0.5; 2],
                eyes: [eyes; 2],
                mouth: 0.,
            },
            [0.5; 2],
            Settings::default(),
            t,
        )
    }
    #[test]
    fn held_closure_clicks_once() {
        let mut g = Gestures::default();
        assert!(frame(&mut g, 0., 0.).is_empty());
        assert_eq!(frame(&mut g, 0.81, 0.), [Event::RightClick]);
        assert!(frame(&mut g, 1.6, 0.).is_empty());
        assert!(frame(&mut g, 1.7, 1.).is_empty());
    }
    #[test]
    fn double_blink_clicks_on_second_release() {
        let mut g = Gestures::default();
        for (t, e) in [(0., 0.), (0.1, 1.), (0.3, 0.)] {
            assert!(frame(&mut g, t, e).is_empty());
        }
        assert_eq!(frame(&mut g, 0.4, 1.), [Event::Click]);
    }
    #[test]
    fn losing_tracking_between_blinks_clears_the_click_sequence() {
        let mut gestures = Gestures::default();
        frame(&mut gestures, 0.0, 0.);
        frame(&mut gestures, 0.1, 1.);
        gestures = Gestures::default();
        frame(&mut gestures, 0.2, 0.);
        assert!(frame(&mut gestures, 0.3, 1.).is_empty());
    }
    #[test]
    fn movement_is_consistent_across_frame_rates() {
        let travel = |fps: u32| {
            let mut gestures = Gestures::default();
            let signal = Signals {
                nose: [0.6, 0.5],
                eyes: [0.4; 2],
                mouth: 0.,
            };
            (0..=fps)
                .flat_map(|i| {
                    gestures.update(signal, [0.5; 2], Settings::default(), i as f64 / fps as f64)
                })
                .map(|e| if let Event::Move(x, _) = e { x } else { 0. })
                .sum::<f32>()
        };
        let at_30 = travel(30);
        assert!(at_30 > 0.);
        assert!((travel(60) / at_30 - 1.).abs() < 0.02);
    }
    #[test]
    fn open_mouth_toggles_once_until_closed() {
        let mut g = Gestures::default();
        let sample = |g: &mut Gestures, mouth, t| {
            g.update(
                Signals {
                    nose: [0.5; 2],
                    eyes: [0.4; 2],
                    mouth,
                },
                [0.5; 2],
                Settings::default(),
                t,
            )
        };
        assert_eq!(sample(&mut g, 0.5, 0.), [Event::Pause]);
        assert!(sample(&mut g, 0.5, 0.9).is_empty());
        assert!(sample(&mut g, 0.1, 1.).is_empty());
        assert_eq!(sample(&mut g, 0.5, 1.2), [Event::Pause]);
    }
    #[test]
    fn holding_a_wink_limits_wheel_rate() {
        let mut g = Gestures::default();
        let sample = |g: &mut Gestures, t| {
            g.update(
                Signals {
                    nose: [0.5; 2],
                    eyes: [0., 0.4],
                    mouth: 0.,
                },
                [0.5; 2],
                Settings::default(),
                t,
            )
        };
        assert_eq!(sample(&mut g, 0.), [Event::Scroll(120)]);
        assert!(sample(&mut g, 0.04).is_empty());
        assert_eq!(sample(&mut g, 0.15), [Event::Scroll(120)]);
    }
}
