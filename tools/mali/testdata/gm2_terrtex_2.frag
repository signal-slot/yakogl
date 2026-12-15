#version 100
/* plan #508 study-tex-terrain: gm2_terrtex_1's taps with the colour a
 * normalised vector mapped to [0, 1] (original reduction; glmark2 terrain
 * fs c549's whole shape)
 * (tools/mali/deqp_ref.sh --instrument shim, Mesa 26.2.1; family TEX_MULTI,
 * docs/notes/mali-tilt-shift.md). */
precision mediump float;
uniform float u_lift;
uniform vec2 u_texels;
uniform sampler2D u_map;
varying vec2 v_uv;
void main() {
    float here = texture2D(u_map, v_uv).x;
    float east = texture2D(u_map, v_uv + vec2(1.0 / u_texels.x, 0.0)).x;
    float north = texture2D(u_map, v_uv + vec2(0.0, 1.0 / u_texels.y)).x;
    vec3 n = normalize(vec3(here - east, here - north, u_lift));
    gl_FragColor = vec4(0.5 * n + 0.5, 1.0);
}
