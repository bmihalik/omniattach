// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Cancellation state of a CLI run. Ctrl-C sets it, long operations check it, and an
//! optional callback forwards the cancellation to the engine's own token.

use crate::{CliError, Result};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Cancellation state of the CLI, set when the user presses Ctrl-C.
#[derive(Clone, Default)]
pub struct Runtime {
    /// True once cancellation was requested.
    cancelled: Arc<AtomicBool>,
    /// Called on cancellation, to stop the engine.
    callback: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Runtime {
    /// A runtime that also calls `callback` when cancelled (to stop the engine).
    pub fn with_cancel_callback(callback: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            callback: Some(Arc::new(callback)),
        }
    }

    /// Marks the run cancelled and calls the callback.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Some(callback) = &self.callback {
            callback();
        }
    }

    /// Fails with CANCELLED (exit 130) once cancelled.
    pub fn check(&self) -> Result<()> {
        if self.cancelled.load(Ordering::SeqCst) {
            Err(CliError::new("CANCELLED", "operation cancelled", 130))
        } else {
            Ok(())
        }
    }

    /// True once cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}
