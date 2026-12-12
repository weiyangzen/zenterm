//! Process resource-limit helpers (`V170_EXTREME_SCALE_SPEC.md` §2 & §3.1).
//!
//! macOS LaunchServices launches `.app` bundles with a conservative soft `RLIMIT_NOFILE`
//! (commonly `256`), which exhausts file descriptors after ~35 open panes / sockets.
//! [`raise_nofile_limit`] raises the soft limit safely via `rustix::process` (`#![forbid(unsafe_code)]`)
//! with a graceful descending ladder so startup never fails on strict kernel caps.

/// Outcome of [`raise_nofile_limit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NofileReport {
    /// Soft limit observed before adjustment (`None` on platforms without `RLIMIT_NOFILE`).
    pub before_soft: Option<u64>,
    /// Hard limit observed before adjustment (`None` when unlimited or unsupported).
    pub hard: Option<u64>,
    /// Effective soft limit after adjustment.
    pub after_soft: Option<u64>,
    /// Whether `setrlimit` succeeded (or soft limit was already `>= target`).
    pub raised: bool,
}

/// Read the current `(soft, hard)` `RLIMIT_NOFILE` values (`None` on non-Unix platforms).
pub fn current_nofile_limit() -> Option<(Option<u64>, Option<u64>)> {
    #[cfg(unix)]
    {
        let cur = rustix::process::getrlimit(rustix::process::Resource::Nofile);
        Some((cur.current, cur.maximum))
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// Raise the process's soft `RLIMIT_NOFILE` up to `target` (never lowering it).
///
/// On macOS, `kern.maxfilesperproc` can reject requests above the kernel ceiling even when
/// `rlim_max == RLIM_INFINITY`. This function therefore clamps to any finite hard limit and
/// tries a descending ladder `[clamped_target, 16_384, 10_240, 4_096]` until `setrlimit`
/// succeeds, returning the observed limits without failing startup.
pub fn raise_nofile_limit(target: u64) -> NofileReport {
    #[cfg(unix)]
    {
        use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

        let cur = getrlimit(Resource::Nofile);
        let before_soft = cur.current;
        let hard = cur.maximum;
        let desired = match hard {
            Some(max) => target.min(max),
            None => target,
        };
        if let Some(soft) = before_soft
            && soft >= desired
        {
            return NofileReport {
                before_soft,
                hard,
                after_soft: Some(soft),
                raised: true,
            };
        }

        let candidates = [desired, 16_384, 10_240, 4_096];
        for cand in candidates {
            let capped = match hard {
                Some(max) => cand.min(max),
                None => cand,
            };
            if let Some(soft) = before_soft
                && capped <= soft
            {
                continue;
            }
            let next = Rlimit {
                current: Some(capped),
                maximum: hard,
            };
            if setrlimit(Resource::Nofile, next).is_ok() {
                let after = getrlimit(Resource::Nofile);
                return NofileReport {
                    before_soft,
                    hard,
                    after_soft: after.current,
                    raised: true,
                };
            }
        }
        let after = getrlimit(Resource::Nofile);
        NofileReport {
            before_soft,
            hard,
            after_soft: after.current,
            raised: false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = target;
        NofileReport {
            before_soft: None,
            hard: None,
            after_soft: None,
            raised: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raise_nofile_never_lowers_and_succeeds() {
        let before = current_nofile_limit();
        let report = raise_nofile_limit(65_536);
        #[cfg(unix)]
        {
            assert!(before.is_some());
            assert!(report.after_soft.is_some());
            if let (Some(b), Some(a)) = (report.before_soft, report.after_soft) {
                assert!(a >= b, "must never lower soft RLIMIT_NOFILE ({b} -> {a})");
            }
            // On macOS / Linux dev hosts, soft limit must be comfortably >= 1024.
            assert!(
                report.after_soft.unwrap_or(0) >= 1024,
                "expected soft limit >= 1024, got {report:?}"
            );
        }
        #[cfg(not(unix))]
        {
            assert!(before.is_none());
            assert!(report.raised);
        }
    }
}
