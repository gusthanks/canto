//! The Spotify Soloist API key, kept in the Secret Service next to the login.
//!
//! Soloist (Spotify's own headless player) needs a developer key the user
//! makes in Spotify's dashboard. It is a password: it never goes to a
//! settings file or a log.

use std::sync::Arc;

use anyhow::Result;
use oo7::Keyring;

const ATTRS: [(&str, &str); 2] = [("service", "canto-soloist"), ("kind", "api-key")];
const LABEL: &str = "Spotify Soloist API key (Canto)";

async fn keyring() -> Result<Arc<Keyring>> {
    let keyring = crate::vault::open().await?;
    if let Err(e) = keyring.unlock().await {
        warn!("Failed to unlock keyring: {e}");
    }
    Ok(keyring)
}

/// The saved key, if there is one.
pub async fn load() -> Option<String> {
    crate::patience::keyring()
        .run("reading the Soloist key", async { Ok(read().await) })
        .await
        .ok()
        .flatten()
}

async fn read() -> Option<String> {
    let keyring = keyring().await.ok()?;
    let items = keyring.search_items(&ATTRS).await.ok()?;
    let secret = items.first()?.secret().await.ok()?;
    let key = String::from_utf8_lossy(secret.as_bytes())
        .trim()
        .to_string();
    (!key.is_empty()).then_some(key)
}

/// Saves `key` (trimmed), replacing the one saved before. An empty key
/// removes it.
pub async fn store(key: &str) -> Result<()> {
    let key = key.trim();
    if key.is_empty() {
        return clear().await;
    }
    crate::patience::keyring()
        .run("saving the Soloist key", async {
            keyring()
                .await?
                .create_item(LABEL, &ATTRS, key.as_bytes(), true)
                .await?;
            Ok(())
        })
        .await?;
    info!("Saved the Soloist key");
    Ok(())
}

pub async fn clear() -> Result<()> {
    crate::patience::keyring()
        .run("removing the Soloist key", async {
            let keyring = keyring().await?;
            for item in keyring.search_items(&ATTRS).await? {
                item.delete().await?;
            }
            Ok(())
        })
        .await
}

/// Runs `future` on a small runtime of its own, for callers outside one
/// (the settings window).
fn block_on<T>(future: impl std::future::Future<Output = T>) -> Result<T> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let output = runtime.block_on(future);
    // Not a plain drop: a keyring call that was given up on can leave a
    // blocked reader behind, and dropping the runtime would wait for it
    runtime.shutdown_background();
    Ok(output)
}

/// Whether a key is saved. Blocks: call it off the main thread.
pub fn is_saved_blocking() -> bool {
    block_on(load()).ok().flatten().is_some()
}

/// [`store`], blocking: call it off the main thread.
pub fn store_blocking(key: &str) -> Result<()> {
    block_on(store(key))?
}
