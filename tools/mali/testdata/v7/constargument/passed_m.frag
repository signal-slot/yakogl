// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform vec4 u;
vec2 g(vec2 q) {
    return q.yx * u.y + vec3(0.25, 4.0, 7.0).xy;
}
vec2 f(vec3 p) {
    return g(p.zy) + p.xz;
}
void main() {
    gl_FragColor = vec4(f(vec3(0.25, 4.0, 7.0).yzx), vec3(0.25, 4.0, 7.0).xz);
}
