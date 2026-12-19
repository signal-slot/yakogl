#version 100
/* terrain post-process chain (original reduction of glmark2 terrain's blur,
 * luminance and overlay fragment shaders in one: three taps of one map, the
 * east and west ones stepped by the reciprocal of a uniform lane, their
 * weighted sum, the luminance of it and the opacity)
 * (tools/mali/deqp_ref.sh --instrument shim, Mesa 26.2.1; family TEX_MULTI,
 * docs/notes/mali-tilt-shift.md). */
precision mediump float;
uniform float u_opacity;
uniform vec2 u_texels;
uniform sampler2D u_map;
varying vec2 v_uv;
void main() {
    vec4 mid = texture2D(u_map, v_uv);
    vec4 east = texture2D(u_map, v_uv + vec2(1.0 / u_texels.x, 0.0));
    vec4 west = texture2D(u_map, v_uv - vec2(1.0 / u_texels.x, 0.0));
    vec4 blur = 0.5 * mid + 0.25 * east + 0.25 * west;
    float v = dot(blur.xyz, vec3(0.299, 0.587, 0.114));
    gl_FragColor = u_opacity * vec4(v, v, v, blur.w);
}
