// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform sampler2D u_normal_map;
uniform sampler2D u_albedo;
uniform vec3 u_light;
varying vec2 v_uv;
varying mat3 v_tbn;
void main() {
    vec3 n = texture2D(u_normal_map, v_uv).xyz * 2.0 - 1.0;
    n = normalize(v_tbn * n);
    float d = max(dot(n, u_light), 0.0);
    gl_FragColor = vec4(texture2D(u_albedo, v_uv).rgb * d, 1.0);
}
