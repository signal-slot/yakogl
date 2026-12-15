#version 100
/* plan #508 study-tex-terrain: three taps of a height map, two stepped by
 * the reciprocal of a uniform lane (original reduction; glmark2 terrain fs
 * c549's look-up form, its colour constants and texels only)
 * (tools/mali/deqp_ref.sh --instrument shim, Mesa 26.2.1; family TEX_MULTI,
 * docs/notes/mali-tilt-shift.md). */
precision mediump float;
uniform vec2 u_texels;
uniform sampler2D u_map;
varying vec2 v_uv;
void main() {
    float here = texture2D(u_map, v_uv).x;
    float east = texture2D(u_map, v_uv + vec2(1.0 / u_texels.x, 0.0)).x;
    float north = texture2D(u_map, v_uv + vec2(0.0, 1.0 / u_texels.y)).x;
    gl_FragColor = vec4(here - east, here - north, 0.0, 1.0);
}
