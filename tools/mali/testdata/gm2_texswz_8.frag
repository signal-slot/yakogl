#version 100
/* #32 plan #367 proto-scene10-487d: a normal from a texture's rgb through a matrix, lit by a constant direction
 * and a constant half vector with a specular power, mediump (original reduction of bump fs 487d's shape)
 * (tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; family TEX_SWIZZLE, see docs/notes/mali-tex-swizzle.md). */
precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_s0;
uniform mat4 u_m;
void main() {
    vec3 n = normalize(vec3(u_m * vec4(texture2D(u_s0, v_uv).rgb * 2.0 - 1.0, 1.0)));
    float d = max(dot(n, normalize(vec3(2.0, 2.0, 1.0))), 0.0);
    float s = pow(max(dot(n, normalize(vec3(1.0, 1.0, 2.0))), 0.0), 100.0);
    gl_FragColor = vec4(0.1, 0.1, 0.1, 1.0) + vec4(0.16, 0.16, 0.16, 1.0) * s + vec4(0.8, 0.8, 0.8, 1.0) * d;
}
