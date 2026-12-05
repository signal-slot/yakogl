// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
pub fn count(text: &str) -> usize {
    text.lines().filter(|l| !l.starts_with('#')).count()
}
