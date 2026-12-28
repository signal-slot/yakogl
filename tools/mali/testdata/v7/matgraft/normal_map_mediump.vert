// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec3 a_pos; attribute vec3 a_n; attribute vec2 a_uv;
uniform mat4 mvp; uniform mat4 model; uniform mat3 nmat;
varying vec3 v_p; varying vec3 v_n; varying vec2 v_uv;
void main() { v_p = (model * vec4(a_pos, 1.0)).xyz; v_n = nmat * a_n; v_uv = a_uv; gl_Position = mvp * vec4(a_pos, 1.0); }
