// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2014 The Android Open Source Project
// dEQP-GLES2.functional.flush_finish.*: the vertex shader of
// es2fFlushFinishTests.cpp (FlushFinishCase::init), verbatim.
attribute highp vec4 a_position;
varying highp vec4 v_coord;
void main (void)
{
    gl_Position = a_position;
    v_coord = a_position;
}
