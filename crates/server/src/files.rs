//! Where a galaxy is kept: files, or in a browser the page's own storage, under the same names.

use std::path::Path;

use anyhow::Result;

#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use super::*;
    use anyhow::Context;

    /// What is kept under that name, if anything is.
    pub fn read(path: &Path) -> Result<Option<String>> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)
                .with_context(|| format!("creating {}", folder.display()))?;
        }
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(std::fs::read_to_string(path)?))
    }

    /// Written aside, then moved over the old file: a crash mid-write loses nothing.
    pub fn write(path: &Path, text: &str) -> Result<()> {
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, text)?;
        std::fs::rename(&temporary, path)?;
        Ok(())
    }

    /// Keeps a copy under another name, unless there is one and `once`.
    pub fn copy(path: &Path, aside: &Path, once: bool) -> Result<bool> {
        if once && aside.exists() {
            return Ok(false);
        }
        std::fs::copy(path, aside)?;
        Ok(true)
    }

    pub fn rename(path: &Path, aside: &Path) -> Result<()> {
        Ok(std::fs::rename(path, aside)?)
    }

    /// Easy to read, for whoever opens the file.
    pub fn json(saved: &impl serde::Serialize) -> Result<String> {
        Ok(serde_json::to_string_pretty(saved)?)
    }
}

#[cfg(target_arch = "wasm32")]
mod disk {
    use super::*;
    use anyhow::anyhow;

    fn storage() -> Result<web_sys::Storage> {
        web_sys::window()
            .and_then(|page| page.local_storage().ok().flatten())
            .ok_or_else(|| anyhow!("this browser keeps nothing for this page"))
    }

    fn key(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "/")
    }

    pub fn read(path: &Path) -> Result<Option<String>> {
        // (Where nothing can be kept, the galaxy is played all the same.)
        Ok(storage()
            .ok()
            .and_then(|kept| kept.get_item(&key(path)).ok().flatten()))
    }

    pub fn write(path: &Path, text: &str) -> Result<()> {
        storage()?
            .set_item(&key(path), text)
            .map_err(|_| anyhow!("no room left in this browser ({} characters)", text.len()))
    }

    /// (A page has little room: only what cannot be read any more is put aside, by `rename`.)
    pub fn copy(_: &Path, _: &Path, _: bool) -> Result<bool> {
        Ok(false)
    }

    pub fn rename(path: &Path, aside: &Path) -> Result<()> {
        let kept = storage()?;
        if let Some(text) = kept.get_item(&key(path)).ok().flatten() {
            kept.remove_item(&key(path)).ok();
            kept.set_item(&key(aside), &text).ok();
        }
        Ok(())
    }

    pub fn json(saved: &impl serde::Serialize) -> Result<String> {
        Ok(serde_json::to_string(saved)?)
    }
}

pub use disk::*;
