#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// dEQP-GLES3 shaders.derivate.dfdx.texture (es3fShaderDerivateTests.cpp,
// TextureDerivateCase): a derivative of a look-up's result. The derivative
// needs the look-up in the quad's helper lanes, so Mesa clears TMU P1's
// per-pixel mask enable (v3d_tex.c:317, nir_opt_load_skip_helpers).
precision highp float;
uniform highp sampler2D s;
uniform vec4 scale;
uniform vec4 bias;
in vec2 v_xy;
layout(location = 0) out vec4 fragColor;
void main()
{
    fragColor = dFdx(texture(s, v_xy)) * scale + bias;
}
