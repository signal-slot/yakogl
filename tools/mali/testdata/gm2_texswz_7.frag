#version 100
/* #32 plan #367 proto-scene10-487d: a matrix times a texture result's rgb mapped to [-1, 1], one texel in both
 * lanes of each column's product, mediump (original reduction of bump fs 487d's normal) (tools/mali/drm_shim_ref.sh
 * run, Mesa 26.2.1; family TEX_SWIZZLE, see docs/notes/mali-tex-swizzle.md). */
precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_s0;
uniform mat4 u_m;
void main() {
    vec3 n = texture2D(u_s0, v_uv).xyz * 2.0 - 1.0;
    gl_FragColor = u_m * vec4(n, 1.0);
}
