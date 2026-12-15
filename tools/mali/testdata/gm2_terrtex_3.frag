#version 100
/* plan #508 study-tex-terrain: two look-ups at one affine coordinate of
 * uniforms and the varying, a third at the varying (original reduction;
 * glmark2 terrain fs 4d26's overlay coordinate and its blend)
 * (tools/mali/deqp_ref.sh --instrument shim, Mesa 26.2.1; family TEX_MULTI,
 * docs/notes/mali-tilt-shift.md). */
precision mediump float;
uniform float u_alpha;
uniform sampler2D u_grass;
uniform sampler2D u_rock;
uniform sampler2D u_blend;
uniform vec2 u_tile;
uniform vec2 u_shift;
varying vec3 v_t;
varying vec3 v_b;
varying vec3 v_n;
varying vec2 v_uv;
void main() {
    vec2 st = u_tile * v_uv + u_shift;
    vec4 g = texture2D(u_grass, st);
    vec4 r = texture2D(u_rock, st);
    gl_FragColor = vec4(vec3(1.0), u_alpha) * mix(g, r, 1.0 - texture2D(u_blend, v_uv));
}
