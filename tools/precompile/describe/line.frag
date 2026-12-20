#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// The stand-in map line program of tests/gc_varying_rows.rs (issue #30241),
// for yakogl-precompile --describe: its test holds the report to that test's pins.
precision highp float;
uniform highp float u_device_pixel_ratio;
uniform highp float u_alpha_discard_threshold;
in highp vec4 v_line_color;
in highp vec4 v_border_color;
in lowp float v_opacity;
in lowp float v_blur;
in mediump float v_floorwidth;
in mediump float v_border_width;
in lowp float v_emissive_strength;
in highp vec2 v_dash;
in highp vec4 v_width2_dilute;
in mediump vec2 v_normal;
in highp float v_gamma_scale;
in highp vec2 v_tile_pos;
in highp float v_linesofar;
in highp vec2 v_uv;
#ifdef RENDER_LINE_GRADIENT
in highp vec2 v_gradient_uv;
#endif
#ifdef RENDER_LINE_PATTERN
in highp vec4 v_pattern_from;
in highp vec4 v_pattern_to;
in highp float v_pattern_scale;
#endif
#ifdef GLOBE
in highp float v_depth;
#endif
#ifdef ELEVATED
in highp float v_height;
in highp vec3 v_pos_world;
#endif
#ifdef FOG
in highp vec3 v_fog_pos;
#endif
#ifdef SHADOWS
in highp vec4 v_pos_light0;
in highp vec4 v_pos_light1;
in highp float v_depth_shadow;
#endif
out highp vec4 o;
void main() {
    highp float s = 0.0;
    s += dot(v_line_color, vec4(1.0));
    s += dot(v_border_color, vec4(1.0));
    s += v_opacity;
    s += v_blur;
    s += v_floorwidth;
    s += v_border_width;
    s += v_emissive_strength;
    s += dot(v_dash, vec2(1.0));
    s += dot(v_width2_dilute, vec4(1.0));
    s += dot(v_normal, vec2(1.0));
    s += v_gamma_scale;
    s += dot(v_tile_pos, vec2(1.0));
    s += v_linesofar;
    s += dot(v_uv, vec2(1.0));
    o = vec4(vec3(fract(s)), 1.0);
}
