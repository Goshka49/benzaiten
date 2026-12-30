//! The conversion of a document for a window, in a process of its own. Nothing here
//! needs a screen.

#[cfg(unix)]
pub mod command_link;
pub mod editor;
pub mod engine;
pub mod path_variable;
pub mod protocol;
pub mod worker;

use std::sync::{Mutex, MutexGuard};

/// A panic elsewhere does not make the content wrong here.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
