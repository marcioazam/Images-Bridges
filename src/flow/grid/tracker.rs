//! When the wait for the new tiles ends: every image arrived, a partial result after the idle polls, or a failure.

use super::GridState;
use crate::flow::generate::ENTER_AFTER;
use std::time::Duration;

/// Neither a pending tile nor a new image this long after the send: nothing is generating.
const START_GRACE: Duration = Duration::from_secs(45);
/// Polls in a row with no pending tile before a partial result is returned.
const IDLE_POLLS: u32 = 3;

#[derive(Debug, PartialEq, Eq)]
pub(in crate::flow) enum Outcome {
    Continue,
    Done(Vec<String>),
    Failed(String),
}

/// Decides the end of the wait; `seen` = a pending tile or a new image showed up already.
#[derive(Debug, Default)]
pub(in crate::flow) struct Tracker {
    seen: bool,
    idle: u32,
}

impl Tracker {
    /// A pending tile or a new image showed up already.
    pub(in crate::flow) fn seen(&self) -> bool {
        self.seen
    }

    pub(in crate::flow) fn observe(
        &mut self,
        fresh: Vec<String>,
        state: &GridState,
        want: usize,
        since_send: Duration,
    ) -> Outcome {
        if fresh.len() >= want {
            return Outcome::Done(fresh);
        }
        if state.pending > 0 {
            self.seen = true;
            self.idle = 0;
            return Outcome::Continue;
        }
        self.seen |= !fresh.is_empty();
        let failure = state.failures.first().or(state.snackbar.as_ref());
        if !self.seen {
            return match failure {
                Some(text) if since_send >= ENTER_AFTER => Outcome::Failed(text.clone()),
                _ if since_send >= START_GRACE => {
                    Outcome::Failed("o Flow não mostrou nenhuma geração".to_owned())
                }
                _ => Outcome::Continue,
            };
        }
        self.idle += 1;
        if self.idle < IDLE_POLLS {
            Outcome::Continue
        } else if fresh.is_empty() {
            Outcome::Failed(
                failure
                    .cloned()
                    .unwrap_or_else(|| "a geração terminou sem imagem".to_owned()),
            )
        } else {
            Outcome::Done(fresh)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(ids: &[&str], pending: usize) -> GridState {
        GridState {
            ids: ids.iter().map(|id| (*id).to_owned()).collect(),
            titles: ids.iter().map(|id| format!("title {id}")).collect(),
            pending,
            ..GridState::default()
        }
    }

    #[test]
    fn the_wait_ends_when_every_image_arrived() {
        let mut tracker = Tracker::default();
        let second = Duration::from_secs(1);
        assert_eq!(
            tracker.observe(vec![], &grid(&[], 2), 2, second),
            Outcome::Continue
        );
        assert_eq!(
            tracker.observe(vec!["a".into()], &grid(&["a"], 1), 2, second),
            Outcome::Continue
        );
        assert_eq!(
            tracker.observe(
                vec!["a".into(), "b".into()],
                &grid(&["a", "b"], 0),
                2,
                second
            ),
            Outcome::Done(vec!["a".into(), "b".into()])
        );
    }

    #[test]
    fn a_partial_result_returns_after_the_idle_polls() {
        let mut tracker = Tracker::default();
        let state = grid(&["a"], 0);
        let t = Duration::from_secs(20);
        assert_eq!(
            tracker.observe(vec![], &grid(&[], 2), 2, t),
            Outcome::Continue
        );
        for _ in 1..IDLE_POLLS {
            assert_eq!(
                tracker.observe(vec!["a".into()], &state, 2, t),
                Outcome::Continue
            );
        }
        assert_eq!(
            tracker.observe(vec!["a".into()], &state, 2, t),
            Outcome::Done(vec!["a".into()])
        );
    }

    #[test]
    fn failures_and_silence_end_the_wait() {
        let mut failed = grid(&[], 0);
        failed.failures = vec!["Falha na geração".to_owned()];
        let mut tracker = Tracker::default();
        assert_eq!(
            tracker.observe(vec![], &failed, 1, Duration::from_secs(1)),
            Outcome::Continue,
            "too early to trust a failure text"
        );
        assert_eq!(
            tracker.observe(vec![], &failed, 1, Duration::from_secs(3)),
            Outcome::Failed("Falha na geração".to_owned())
        );
        let mut silent = Tracker::default();
        assert_eq!(
            silent.observe(vec![], &grid(&[], 0), 1, START_GRACE),
            Outcome::Failed("o Flow não mostrou nenhuma geração".to_owned())
        );
        let mut ended = Tracker::default();
        let mut snack = grid(&[], 0);
        assert_eq!(
            ended.observe(vec![], &grid(&[], 1), 1, Duration::ZERO),
            Outcome::Continue
        );
        snack.snackbar = Some("Não foi possível gerar".to_owned());
        for _ in 1..IDLE_POLLS {
            assert_eq!(
                ended.observe(vec![], &snack, 1, Duration::ZERO),
                Outcome::Continue
            );
        }
        assert_eq!(
            ended.observe(vec![], &snack, 1, Duration::ZERO),
            Outcome::Failed("Não foi possível gerar".to_owned())
        );
    }
}
