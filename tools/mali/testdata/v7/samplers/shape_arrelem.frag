/* elements of a sampler array passed as parameters beside a value: a shape written for this set */
precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_t[3];
uniform vec2 u_off;
vec4 look(float k, sampler2D s) { return texture2D(s, v_uv + u_off) * k; }
void main() { gl_FragColor = look(v_uv.x, u_t[2]) * look(v_uv.y, u_t[0]); }
