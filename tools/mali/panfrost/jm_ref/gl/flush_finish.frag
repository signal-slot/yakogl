// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2014 The Android Open Source Project
// dEQP-GLES2.functional.flush_finish.*: the fragment shader of
// es2fFlushFinishTests.cpp (FlushFinishCase::init, NUM_ITERS_IN_SHADER
// 10), verbatim.
uniform mediump int u_numIters;
varying mediump vec4 v_coord;
void main (void)
{
    highp vec4 color = v_coord;
    for (int i = 0; i < 10; i++)
        color = sin(color);
    gl_FragColor = color;
}
