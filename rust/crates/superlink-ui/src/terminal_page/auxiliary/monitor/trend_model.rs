use super::*;

pub(super) struct Plot {
    pub down: Vec<(f32, f64)>,
    pub up: Vec<(f32, f64)>,
    pub scale: f64,
    pub peak: f64,
}

pub(super) fn prepare(history: &VecDeque<Sample>, network: bool, now: Instant) -> Plot {
    let mut plot = Plot {
        down: Vec::new(),
        up: Vec::new(),
        scale: if network { 1. } else { 100. },
        peak: 0.,
    };
    for sample in history.iter().rev().take(60).rev() {
        let Some(age) = now.checked_duration_since(sample.at) else {
            continue;
        };
        if age.as_secs_f64() > 60. {
            continue;
        }
        let (down, up) = if network {
            (sample.down, sample.up)
        } else {
            (sample.cpu, 0.)
        };
        if !down.is_finite() || !up.is_finite() {
            continue;
        }
        let x = 1. - age.as_secs_f32() / 60.;
        let down = if network {
            down.max(0.)
        } else {
            down.clamp(0., 100.)
        };
        let up = up.max(0.);
        plot.down.push((x, down));
        plot.up.push((x, up));
        if network {
            plot.peak = plot.peak.max(down).max(up);
            plot.scale = plot.peak.max(1.);
        }
    }
    plot
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(at: Instant, cpu: f64, down: f64, up: f64) -> Sample {
        Sample { at, cpu, down, up }
    }

    #[test]
    fn chart_distinguishes_no_samples_one_point_and_a_line() {
        let now = Instant::now();
        let mut history = VecDeque::new();
        assert!(prepare(&history, false, now).down.is_empty());
        history.push_back(sample(now - Duration::from_secs(10), 7.3, 0., 0.));
        let first = prepare(&history, false, now);
        assert_eq!(first.down.len(), 1);
        assert!((first.down[0].0 - 5. / 6.).abs() < 0.001);
        assert_eq!(first.down[0].1, 7.3);
        assert_eq!(first.scale, 100.);
        history.push_back(sample(now, 20., 0., 0.));
        assert_eq!(prepare(&history, false, now).down.last(), Some(&(1., 20.)));
    }

    #[test]
    fn stale_future_and_invalid_samples_cannot_draw_a_false_history() {
        let now = Instant::now();
        let history = VecDeque::from([
            sample(now - Duration::from_secs(61), 30., 1., 1.),
            sample(now, f64::NAN, 1., 1.),
            sample(now + Duration::from_secs(1), 30., 1., 1.),
        ]);
        assert!(prepare(&history, false, now).down.is_empty());
    }

    #[test]
    fn network_axes_cover_both_directions_and_preserve_real_zeroes() {
        let now = Instant::now();
        let history = VecDeque::from([sample(now, 0., 0., 4096.)]);
        let plot = prepare(&history, true, now);
        assert_eq!(plot.scale, 4096.);
        assert_eq!(plot.peak, 4096.);
        assert_eq!(plot.down[0], (1., 0.));
        assert_eq!(plot.up[0], (1., 4096.));
        let history = VecDeque::from(vec![sample(now, 0., 0., 0.); 100]);
        assert_eq!(prepare(&history, true, now).down.len(), 60);
        assert_eq!(prepare(&history, true, now).peak, 0.);
    }
}
