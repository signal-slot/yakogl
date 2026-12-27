/* an array of structures of values and samplers, read in part: a shape written for this set */
precision mediump float;
varying vec2 v_uv;
struct S { float k; sampler2D t; };
uniform S u_s[3];
uniform float u_after;
void main() { gl_FragColor = texture2D(u_s[1].t, v_uv) * u_s[0].k * u_after; }
