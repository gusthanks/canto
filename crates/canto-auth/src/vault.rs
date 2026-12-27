//! The keyring Canto files its secrets under, opened once inside a sandbox.
//!
//! Outside a sandbox `oo7` talks to the desktop's Secret Service and every
//! call here opens it again, as before. Inside a Flatpak the keyring is a
//! file in the app's own data folder, and opening it asks the desktop's
//! Secret portal for the key. That question is the only part that leaves the
//! app, and on one Hyprland notebook the portal answered it once and never
//! again in the same run. So inside a sandbox the first keyring that opened is
//! kept and shared by the login, the session token and the Soloist key.
//!
//! The file keyring holds no connection, so it is safe to keep across the
//! runtimes this crate is called from. The Secret Service one is not kept:
//! its connection belongs to the runtime that made it.

use std::future::Future;
use std::path::Path;
use std::sync::Arc;

use oo7::Keyring;
use tokio::sync::Mutex;

/// Opens a thing once and hands the same one to every later caller.
pub(crate) struct Kept<T> {
    kept: Mutex<Option<Arc<T>>>,
}

impl<T> Kept<T> {
    pub(crate) const fn new() -> Self {
        Self {
            kept: Mutex::const_new(None),
        }
    }

    /// The kept one, or a new one from `open`. Callers that arrive while one
    /// is being opened wait for it instead of opening a second. A failed
    /// `open` keeps nothing, so the next caller tries again.
    pub(crate) async fn get<E, Fut>(&self, open: impl FnOnce() -> Fut) -> Result<Arc<T>, E>
    where
        Fut: Future<Output = Result<T, E>>,
    {
        let mut kept = self.kept.lock().await;
        if let Some(found) = kept.as_ref() {
            return Ok(Arc::clone(found));
        }
        let opened = Arc::new(open().await?);
        *kept = Some(Arc::clone(&opened));
        Ok(opened)
    }
}

static SANDBOX_KEYRING: Kept<Keyring> = Kept::new();

fn sandboxed() -> bool {
    Path::new("/.flatpak-info").exists()
}

/// The keyring to file under.
pub(crate) async fn open() -> oo7::Result<Arc<Keyring>> {
    if sandboxed() {
        SANDBOX_KEYRING.get(Keyring::new).await
    } else {
        Ok(Arc::new(Keyring::new().await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[tokio::test]
    async fn the_second_caller_gets_the_first_one_without_opening_again() {
        let opened = AtomicU32::new(0);
        let kept = Kept::<u32>::new();
        let open = || async { Ok::<_, ()>(opened.fetch_add(1, Ordering::SeqCst) + 1) };

        let (first, second) = tokio::join!(kept.get(open), kept.get(open));
        let third = kept.get(open).await;

        assert_eq!(
            opened.load(Ordering::SeqCst),
            1,
            "inside a sandbox every opening asks the portal; three callers must cost one question"
        );
        assert_eq!(*first.unwrap(), 1);
        assert_eq!(*second.unwrap(), 1);
        assert_eq!(*third.unwrap(), 1);
    }

    #[tokio::test]
    async fn a_failed_opening_is_not_kept() {
        let kept = Kept::<u32>::new();

        let failed = kept.get(|| async { Err::<u32, _>("no portal") }).await;
        let later = kept.get(|| async { Ok::<_, &str>(7) }).await;

        assert_eq!(failed.unwrap_err(), "no portal");
        assert_eq!(*later.unwrap(), 7);
    }
}
