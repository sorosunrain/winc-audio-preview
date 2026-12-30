//! Track duration fixes the format, step size and width for the lifetime of the tab.
use std::time::Duration;

#[derive(Clone, Copy)]
pub struct Clock(pub f64);

impl Clock {
    pub fn unit(self) -> &'static str {
        if self.0 < 10.0 {
            "s"
        } else {
            ""
        }
    }
    pub fn step(self) -> f64 {
        if self.0 < 1.0 {
            0.01
        } else if self.0 < 10.0 {
            0.1
        } else {
            1.0
        }
    }
    pub fn interval(self) -> Duration {
        Duration::from_millis(if self.0 < 10.0 {
            40
        } else if self.0 < 90.0 {
            80
        } else {
            125
        })
    }
    pub fn display(self, value: f64) -> String {
        if self.0 < 1.0 {
            return format!("{value:.3}");
        }
        if self.0 < 10.0 {
            return format!("{value:.2}");
        }
        let t = value as u64;
        if self.0 >= 3600.0 {
            let digits = (self.0 as u64 / 3600).to_string().len();
            format!("{:0digits$}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
        } else {
            format!("{:02}:{:02}", t / 60, t % 60)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Clock;
    #[test]
    fn subsecond_precision() {
        assert_eq!(Clock(0.25).display(0.01), "0.010");
        assert_eq!(Clock(1.72).display(0.1), "0.10");
        assert_eq!(Clock(10.0).display(1.0), "00:01");
    }
    #[test]
    fn stable_hours() {
        let clock = Clock(36001.0);
        for (t, label) in [
            (0., "00:00:00"),
            (3599.9, "00:59:59"),
            (3600., "01:00:00"),
            (36000., "10:00:00"),
        ] {
            assert_eq!(clock.display(t), label);
        }
        assert_eq!(Clock(3600.).display(0.), "0:00:00");
    }
}
