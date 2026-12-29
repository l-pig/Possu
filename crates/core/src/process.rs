use std::time::Instant;
#[derive(Clone, Copy)]
pub struct Memory {
    pub private_ws: Option<u64>,
    pub total_ws: u64,
    pub peak_ws: u64,
    pub commit: u64,
}
#[derive(Clone, Copy)]
pub struct Counters {
    pub at: Instant,
    pub ticks: Option<u64>,
    pub uptime: Option<u64>,
    pub io: Option<(u64, u64)>,
    pub memory: Option<Memory>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Rates {
    pub cpu: Option<f64>,
    pub io: Option<(u64, u64)>,
}
impl Counters {
    pub fn rates(&self, previous: Option<&Self>, cores: usize) -> Rates {
        let mut cpu = None;
        let mut rates = None;
        if let Some(prev) = previous {
            let dt = self.at.duration_since(prev.at).as_secs_f64();
            if dt > 0. {
                if let (Some(a), Some(b)) = (prev.ticks, self.ticks) {
                    cpu = Some(
                        (b.saturating_sub(a) as f64 / 100_000. / dt / cores.max(1) as f64)
                            .min(100.),
                    );
                }
                if let (Some((r, w)), Some((rr, ww))) = (prev.io, self.io) {
                    rates = Some((
                        (rr.saturating_sub(r) as f64 / dt) as u64,
                        (ww.saturating_sub(w) as f64 / dt) as u64,
                    ));
                }
            }
        }

        Rates { cpu, io: rates }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rates_handle_missing_and_reset_counters() {
        let before = Counters {
            at: Instant::now(),
            ticks: Some(0),
            uptime: None,
            io: Some((1024, 512)),
            memory: None,
        };
        let after = Counters {
            at: before.at + std::time::Duration::from_secs(2),
            ticks: Some(10_000_000),
            io: Some((3072, 0)),
            ..before
        };
        assert_eq!(
            after.rates(Some(&before), 4),
            Rates {
                cpu: Some(12.5),
                io: Some((1024, 0))
            }
        );
        assert_eq!(before.rates(Some(&before), 4), Rates::default());
        assert_eq!(after.rates(None, 4), Rates::default());
    }
}
