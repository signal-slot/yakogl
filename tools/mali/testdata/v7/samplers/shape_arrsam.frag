/* an array of structures of samplers only, read in part, between plain samplers: a shape written for this set */
precision mediump float;
varying vec2 v_uv;
struct S { sampler2D a; samplerCube b; sampler2D c; };
uniform sampler2D u_first;
uniform S u_s[3];
uniform sampler2D u_last;
void main() { gl_FragColor = texture2D(u_s[1].c, v_uv) + texture2D(u_s[0].a, v_uv) + texture2D(u_last, v_uv) + texture2D(u_first, v_uv); }
