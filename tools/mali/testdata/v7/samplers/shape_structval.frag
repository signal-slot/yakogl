/* a structure of a value and a sampler passed as a parameter: a shape written for this set */
precision mediump float;
varying vec2 v_uv;
struct S { vec2 off; sampler2D t; float k; };
uniform S u_s;
vec4 look(S s, vec2 p) { return texture2D(s.t, p + s.off) * s.k; }
void main() { gl_FragColor = look(u_s, v_uv); }
