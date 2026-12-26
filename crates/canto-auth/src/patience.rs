//! A time limit for every conversation with the keyring.
//!
//! A keyring call talks to another program: the Secret Service on the session
//! bus or, inside a Flatpak, the desktop's Secret portal. Nothing makes that
//! program answer. The player handles its commands one at a time, so a call
//! that never returned stopped everything queued behind it: on a first start
//! the logout that clears the keyring ran first, and "Log in with Spotify"
//! did nothing at all, with not a line in the log.
//!
//! [`Patience::run`] gives a call a time limit. A keyring that stayed silent
//! is then left alone for a while, so each later call fails at once instead
//! of waiting the limit again; after that it gets another chance.

use std::future::Future;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};

/// Inside a Flatpak the keyring is reached through the portal, which asks the
/// user nothing: a few seconds are plenty.
const SANDBOX_LIMIT: Duration = Duration::from_secs(8);
/// Outside one, the Secret Service may be showing its "unlock the keyring"
/// prompt, and the call returns when the user has typed the password.
const DESKTOP_LIMIT: Duration = Duration::from_secs(60);
/// How long a keyring that did not answer is left alone.
const QUIET_AFTER_SILENCE: Duration = Duration::from_secs(60);

pub(crate) struct Patience {
    limit: Duration,
    quiet: Duration,
    silent_since: Mutex<Option<Instant>>,
}

impl Patience {
    pub(crate) const fn new(limit: Duration, quiet: Duration) -> Self {
        Self {
            limit,
            quiet,
            silent_since: Mutex::new(None),
        }
    }

    /// Runs `work` (one keyring conversation, named by `what` for the log)
    /// and gives up when it takes longer than the limit.
    pub(crate) async fn run<T>(
        &self,
        what: &str,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        let left_alone = self
            .silent_since
            .lock()
            .ok()
            .and_then(|since| *since)
            .is_some_and(|since| since.elapsed() < self.quiet);
        if left_alone {
            return Err(anyhow!(
                "the keyring did not answer a moment ago; not asking it again yet ({what})"
            ));
        }
        match tokio::time::timeout(self.limit, work).await {
            Ok(answer) => {
                // It answered, even if with an error
                if let Ok(mut since) = self.silent_since.lock() {
                    *since = None;
                }
                answer
            }
            Err(_) => {
                if let Ok(mut since) = self.silent_since.lock() {
                    *since = Some(Instant::now());
                }
                warn!(
                    "The keyring did not answer in {:?} ({what}); going on without it",
                    self.limit
                );
                Err(anyhow!(
                    "the keyring did not answer in {:?} ({what})",
                    self.limit
                ))
            }
        }
    }
}

/// The limit every keyring call of this crate runs under.
pub(crate) fn keyring() -> &'static Patience {
    static KEYRING: OnceLock<Patience> = OnceLock::new();
    KEYRING.get_or_init(|| {
        let sandboxed = std::path::Path::new("/.flatpak-info").exists();
        let limit = if sandboxed {
            SANDBOX_LIMIT
        } else {
            DESKTOP_LIMIT
        };
        Patience::new(limit, QUIET_AFTER_SILENCE)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    const LIMIT: Duration = Duration::from_millis(100);
    const QUIET: Duration = Duration::from_millis(300);

    /// A keyring that never answers, counting how often it was asked.
    async fn silent(asked: &AtomicU32) -> Result<()> {
        asked.fetch_add(1, Ordering::SeqCst);
        std::future::pending::<()>().await;
        Ok(())
    }

    #[tokio::test]
    async fn a_silent_keyring_is_given_up_on_and_then_left_alone() {
        let patience = Patience::new(LIMIT, QUIET);
        let asked = AtomicU32::new(0);

        // The test's own guard: without the limit this would wait forever
        let started = Instant::now();
        let first = tokio::time::timeout(
            Duration::from_secs(3),
            patience.run("clearing the login", silent(&asked)),
        )
        .await
        .expect("a keyring that never answers must not hold the caller");
        assert!(first.is_err());
        assert!(started.elapsed() >= LIMIT);
        assert_eq!(asked.load(Ordering::SeqCst), 1);

        // Right after: not asked again, and no second wait
        let started = Instant::now();
        let second = patience.run("saving the login", silent(&asked)).await;
        assert!(second.is_err());
        assert!(started.elapsed() < LIMIT, "waited {:?}", started.elapsed());
        assert_eq!(
            asked.load(Ordering::SeqCst),
            1,
            "a silent keyring was asked again at once"
        );

        // Later it gets another chance
        tokio::time::sleep(QUIET).await;
        let third = patience.run("saving the login", async { Ok(7) }).await;
        assert_eq!(third.unwrap(), 7);
    }

    #[tokio::test]
    async fn an_answer_is_passed_on_even_when_it_is_an_error() {
        let patience = Patience::new(LIMIT, QUIET);
        let refused = patience
            .run("reading the login", async {
                Err::<(), _>(anyhow!("Empty keyring"))
            })
            .await;
        assert_eq!(refused.unwrap_err().to_string(), "Empty keyring");
        // An error is an answer: the keyring is asked again right away
        let asked = AtomicU32::new(0);
        let next = patience
            .run("reading the login", async {
                asked.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .await;
        assert!(next.is_ok());
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }
}
