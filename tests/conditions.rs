use app::actions::conditions::{
    Interval,
    State::{self, *},
    evaluate, with_recovery,
};
use laravel::{prelude::*, time::Timestamp};

const HOUR: i64 = 3_600_000_000;

fn series(parts: &[(i64, State)]) -> laravel::Result<Vec<Interval>> {
    let mut from = "2026-10-24T23:00:00Z".parse::<Timestamp>()?;
    parts
        .iter()
        .map(|&(minutes, state)| {
            let to = from.checked_add(minutes.minutes())?;
            let interval = Interval { from, to, state };
            from = to;
            Ok(interval)
        })
        .collect()
}

#[laravel::test]
fn recovery_needs_uninterrupted_good_data_and_resets_after_relapse() -> laravel::Result<()> {
    let readings = series(&[
        (10, MeasuredOutside),
        (5, WithinRange),
        (5, Unknown),
        (10, MeasuredOutside),
        (10, WithinRange),
    ])?;
    for len in [3, 4, 5] {
        let result = with_recovery(&readings[..len], HOUR / 6, None, HOUR / 6)?;
        assert_eq!(result.confirmed.len(), 1);
        let episode = &result.confirmed[0];
        assert_eq!(episode.continuing, len < 5);
        assert_eq!(episode.to, readings[len - 1].to);
        assert_eq!(episode.unknown_microseconds, HOUR / 12);
    }
    Ok(())
}

#[laravel::test]
fn a_long_silence_before_a_short_excursion_has_the_same_warning_after_restart() -> laravel::Result<()> {
    let readings = series(&[(720, Unknown), (480, Unknown), (5, MeasuredOutside)])?;
    for window in [None, Some(8 * HOUR)] {
        let full = evaluate(&readings, 8 * HOUR, window)?;
        let recent = evaluate(&readings[1..], 8 * HOUR, window)?;
        assert_eq!(full.uncertain[0].threshold_at, readings[2].from);
        assert_eq!(full.uncertain[0].from, recent.uncertain[0].from);
    }
    Ok(())
}

#[laravel::test]
fn silence_never_proves_exposure() -> laravel::Result<()> {
    for window in [None, Some(12 * HOUR)] {
        let result = evaluate(&series(&[(480, Unknown)])?, 8 * HOUR, window)?;
        assert!(result.confirmed.is_empty() && result.uncertain.is_empty());
    }
    assert_eq!(State::required([WithinRange, Unknown].into_iter()), Unknown);
    assert_eq!(State::required([Unknown, MeasuredOutside].into_iter()), MeasuredOutside);
    Ok(())
}

#[laravel::test]
fn continuous_threshold_uses_elapsed_time_across_madrid_clock_change() -> laravel::Result<()> {
    let readings = series(&[(475, MeasuredOutside), (5, MeasuredOutside), (240, MeasuredOutside)])?;
    assert!(evaluate(&readings[..1], 8 * HOUR, None)?.confirmed.is_empty());
    for n in [2, 3] {
        let result = evaluate(&readings[..n], 8 * HOUR, None)?;
        assert_eq!(result.confirmed.len(), 1);
        assert_eq!(result.confirmed[0].threshold_at.to_string(), "2026-10-25T07:00:00Z");
        assert!(result.uncertain.is_empty());
    }
    Ok(())
}

#[laravel::test]
fn filling_a_gap_resolves_uncertainty_without_guessing() -> laravel::Result<()> {
    for middle in [Unknown, WithinRange, MeasuredOutside] {
        let readings = series(&[(360, MeasuredOutside), (60, middle), (120, MeasuredOutside)])?;
        let result = evaluate(&readings, 8 * HOUR, None)?;
        assert_eq!(result.confirmed.len(), usize::from(middle == MeasuredOutside));
        assert_eq!(result.uncertain.len(), usize::from(middle == Unknown));
        let rolling = evaluate(&readings, 8 * HOUR, Some(9 * HOUR))?;
        assert_eq!(rolling.confirmed.len(), 1);
        assert_eq!(
            rolling.confirmed[0].measured_microseconds,
            if middle == MeasuredOutside { 9 * HOUR } else { 8 * HOUR }
        );
        let shorter = evaluate(&readings, 8 * HOUR, Some(8 * HOUR))?;
        assert_eq!(shorter.uncertain.len(), usize::from(middle == Unknown));
    }
    Ok(())
}
