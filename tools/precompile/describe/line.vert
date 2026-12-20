#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// The stand-in map line program of tests/gc_varying_rows.rs (issue #30241),
// for yakogl-precompile --describe: its test holds the report to that test's pins.
precision highp float;
#define scale 0.015873016
layout(location = 0) in highp ivec2 a_pos_normal;
layout(location = 1) in highp uvec4 a_data;
layout(location = 2) in highp vec4 a_color;
layout(location = 3) in highp vec4 a_border;
layout(location = 4) in highp vec4 a_props;
uniform highp mat4 u_matrix;
uniform highp vec2 u_units_to_pixels;
uniform mediump float u_ratio;
uniform highp float u_device_pixel_ratio;
uniform highp vec2 u_dash;
uniform highp float u_tile_units;
out highp vec4 v_line_color;
out highp vec4 v_border_color;
out lowp float v_opacity;
out lowp float v_blur;
out mediump float v_floorwidth;
out mediump float v_border_width;
out lowp float v_emissive_strength;
out highp vec2 v_dash;
out highp vec4 v_width2_dilute;
out mediump vec2 v_normal;
out highp float v_gamma_scale;
out highp vec2 v_tile_pos;
out highp float v_linesofar;
out highp vec2 v_uv;
#ifdef RENDER_LINE_GRADIENT
out highp vec2 v_gradient_uv;
#endif
#ifdef RENDER_LINE_PATTERN
out highp vec4 v_pattern_from;
out highp vec4 v_pattern_to;
out highp float v_pattern_scale;
#endif
#ifdef GLOBE
out highp float v_depth;
#endif
#ifdef ELEVATED
out highp float v_height;
out highp vec3 v_pos_world;
#endif
#ifdef FOG
out highp vec3 v_fog_pos;
#endif
#ifdef SHADOWS
out highp vec4 v_pos_light0;
out highp vec4 v_pos_light1;
out highp float v_depth_shadow;
#endif
void main() {
    float ANTIALIASING = 1.0 / u_device_pixel_ratio / 2.0;
    vec2 a_extrude = vec2(ivec2(a_data.xy) - 128);
    v_linesofar = float((a_data.z >> 2u) + a_data.w * 64u) * 2.0;
    vec2 pos = vec2(a_pos_normal >> 1);
    mediump vec2 normal = vec2(a_pos_normal & 1);
    normal.y = normal.y * 2.0 - 1.0;
    v_normal = normal;
    float gapwidth = a_props.x / 2.0;
    float halfwidth = a_props.y / 2.0;
    float offset = -1.0 * a_props.z;
    float inset = gapwidth + (gapwidth > 0.0 ? ANTIALIASING : 0.0);
    float outset = gapwidth + halfwidth * (gapwidth > 0.0 ? 2.0 : 1.0) + (halfwidth == 0.0 ? 0.0 : ANTIALIASING);
    mediump vec2 dist = outset * a_extrude * scale;
    mediump vec2 offset2 = offset * a_extrude * scale * normal.y;
    vec4 p0 = u_matrix * vec4(pos + offset2 / u_ratio, 0.0, 1.0);
    vec4 p1 = u_matrix * vec4(pos + offset2 / u_ratio + dist / u_ratio, 0.0, 1.0);
    gl_Position = p1;
    float l0 = length(dist);
    float l1 = length((p1.xy - p0.xy) / p1.w * u_units_to_pixels);
    v_gamma_scale = l0 / max(l1, 1e-6);
    v_width2_dilute = vec4(outset, inset, a_props.w, halfwidth);
    v_line_color = a_color;
    v_border_color = a_border;
    v_opacity = a_props.w;
    v_blur = a_props.z * 0.5;
    v_floorwidth = floor(a_props.y);
    v_border_width = a_border.a * 4.0;
    v_emissive_strength = a_color.a * 0.25;
    v_dash = u_dash * a_props.xy;
    v_tile_pos = pos / u_tile_units;
    v_uv = vec2(v_linesofar / 1024.0, normal.y * 0.5 + 0.5);
#ifdef RENDER_LINE_GRADIENT
    v_gradient_uv = v_uv;
#endif
#ifdef RENDER_LINE_PATTERN
    v_pattern_from = a_color; v_pattern_to = a_border; v_pattern_scale = a_props.x;
#endif
#ifdef GLOBE
    v_depth = gl_Position.z / gl_Position.w;
#endif
#ifdef ELEVATED
    v_height = a_props.x; v_pos_world = p0.xyz;
#endif
#ifdef FOG
    v_fog_pos = p1.xyz;
#endif
#ifdef SHADOWS
    v_pos_light0 = p0; v_pos_light1 = p1; v_depth_shadow = p1.z;
#endif
}
