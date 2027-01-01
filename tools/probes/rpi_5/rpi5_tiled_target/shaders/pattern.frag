#version 100
/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* rpi5_tiled_target: src/tiled_core.c's tiled_pattern(x, y, tag): R and G the
 * low bytes of the pixel's x and y, B their upper bits (x in the low nibble),
 * A the tag. Every value is a byte over 255, which an RGBA8 target stores
 * exactly. */
precision highp float;
uniform float u_alpha;
void main() {
	vec2 p = floor(gl_FragCoord.xy);
	vec2 hi = floor(p / 256.0);
	vec2 lo = p - hi * 256.0;
	gl_FragColor = vec4(lo.x / 255.0, lo.y / 255.0, (hi.x + hi.y * 16.0) / 255.0, u_alpha);
}
