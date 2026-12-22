//! Progress updates emitted by workspace operations.

#[derive(Clone, Copy)]
pub enum Update<'a> {
    Phase(&'a str),
    Task { label: &'a str, message: &'a str },
    TaskFinished { warning: Option<&'a str> },
    Substeps { completed: usize, total: usize },
    Warning(&'a str),
    Detail(&'a str),
    Done(&'a str),
    Finding(&'a crate::Check),
}

impl<'a> Update<'a> {
    pub fn task(label: &'a str, message: &'a str) -> Self {
        Self::Task { label, message }
    }

    pub fn substeps(completed: usize, total: usize) -> Self {
        Self::Substeps { completed, total }
    }

    pub fn message(self) -> &'a str {
        match self {
            Self::Phase(message)
            | Self::Task { message, .. }
            | Self::Warning(message)
            | Self::Detail(message)
            | Self::Done(message) => message,
            Self::Finding(check) => &check.message,
            Self::TaskFinished { warning } => warning.unwrap_or_default(),
            Self::Substeps { .. } => "",
        }
    }
}

/// Floor the combined progress of equally weighted phases and their substeps.
pub fn percentage(phases_done: usize, phases: usize, substeps_done: usize, substeps: usize) -> u16 {
    if phases == 0 || phases_done >= phases {
        return 100;
    }
    let phase_units = (phases_done as u128) * 100;
    let sub_units = if substeps == 0 {
        0
    } else {
        (substeps_done.min(substeps) as u128) * 100 / substeps as u128
    };
    ((phase_units + sub_units) / phases as u128).min(100) as u16
}

#[cfg(test)]
mod tests {
    use super::percentage;

    #[test]
    fn percentage_rounds_down_across_phases_and_substeps() {
        assert_eq!(percentage(0, 3, 0, 2), 0);
        assert_eq!(percentage(0, 3, 1, 2), 16);
        assert_eq!(percentage(0, 3, 2, 2), 33);
        assert_eq!(percentage(1, 3, 1, 2), 50);
        assert_eq!(percentage(2, 3, 1, 2), 83);
        assert_eq!(percentage(3, 3, 0, 0), 100);
        assert_eq!(percentage(1, 6, 0, 0), 16);
        assert_eq!(percentage(0, 0, 0, 0), 100);
        assert_eq!(percentage(0, 1, 9, 2), 100);
    }

    #[test]
    fn progress_never_decreases_at_phase_boundaries() {
        for phases in 1..=12 {
            for substeps in 1..=12 {
                let mut previous = 0;
                for phase in 0..phases {
                    for completed in 0..=substeps {
                        let current = percentage(phase, phases, completed, substeps);
                        let expected = 100 * (phase * substeps + completed) / (phases * substeps);
                        assert_eq!(usize::from(current), expected);
                        assert!(current >= previous);
                        previous = current;
                    }
                }
                assert_eq!(previous, 100);
            }
        }
    }
}
