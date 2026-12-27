// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// An attribute whose only use the back end folds after the link numbered
// it (tools/mali/testdata/vsattr_latefold.vert): d takes record 1 and its
// descriptor with no load (docs/notes/mali-builtin-inputs.md, "Attribute
// records: the locations Mesa numbers").
attribute highp vec4 p;
attribute highp vec4 d;
attribute highp vec4 b;
varying mediump vec4 v;
void main(){ gl_Position = p; v = b + d * vec4(0.0, -0.0, 0.0, 0.0); }
