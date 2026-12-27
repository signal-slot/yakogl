#version 100
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2014 The Android Open Source Project
// dEQP-GLES2.functional.attribute_location.bind_aliasing.max_cond_float: the fragment shader (max_inactive_float's is the same), verbatim
// from the test log of pf_deqp --mock (VK-GL-CTS at CTS_COMMIT of
// tools/cts/mali-deqp-build.sh, glsAttributeLocationTests.cpp).

varying mediump vec4 v_color;
void main (void)
{
	gl_FragColor = v_color;
}
