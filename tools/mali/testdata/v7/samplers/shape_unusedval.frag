/* a structure whose values no code reads: a shape written for this set */
precision mediump float;
varying vec2 v_uv;
struct S { float k; sampler2D t; };
uniform S u_s[2];
uniform float u_after;
void main() { gl_FragColor = texture2D(u_s[0].t, v_uv) + texture2D(u_s[1].t, v_uv) * u_after; }
