#version 100
/* plan #508 study-tex-terrain: gm2_terrtex_3 with a scaled normal map at
 * the same coordinate turned by the tangent frame (original reduction;
 * glmark2 terrain fs 4d26's look-ups and normal, without the light)
 * (tools/mali/deqp_ref.sh --instrument shim, Mesa 26.2.1; family TEX_MULTI,
 * docs/notes/mali-tilt-shift.md). */
precision mediump float;
uniform float u_alpha;
uniform sampler2D u_grass;
uniform sampler2D u_rock;
uniform sampler2D u_bumps;
uniform sampler2D u_blend;
uniform float u_bumpiness;
uniform vec2 u_tile;
uniform vec2 u_shift;
varying vec3 v_t;
varying vec3 v_b;
varying vec3 v_n;
varying vec2 v_uv;
void main() {
    vec2 st = u_tile * v_uv + u_shift;
    vec3 bump = texture2D(u_bumps, st).xyz * 2.0 - 1.0;
    bump.xy *= u_bumpiness;
    bump = normalize(bump);
    vec4 base = vec4(vec3(1.0), u_alpha) *
        mix(texture2D(u_grass, st), texture2D(u_rock, st), 1.0 - texture2D(u_blend, v_uv));
    vec3 n = normalize(mat3(v_t, v_b, v_n) * bump);
    gl_FragColor = vec4(base.xyz * (0.5 * n + 0.5), base.w);
}
