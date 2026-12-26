/* plain samplers passed to one function: a shape written for this set */
precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_a, u_b;
vec4 look(sampler2D s) { return texture2D(s, v_uv); }
void main() { gl_FragColor = look(u_b) + look(u_a) * 0.5; }
