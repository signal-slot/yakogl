// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The methods of [`Shader`](super::Shader) and [`Builder`](super::Builder),
//! one file per topic; the types are in the parent module.

use super::super::Defect;

mod access;
mod builder;
mod cf_edit;
mod cf_move;
mod compact;
mod create;
mod dominance;
mod index;
mod insert;
mod query;
mod tex;
mod uses;
mod walk;

pub use compact::{compact_linked, Rows};
pub(super) use index::InstrNumbers;
