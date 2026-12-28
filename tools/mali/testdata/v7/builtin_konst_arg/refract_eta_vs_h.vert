attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(refract(normalize(a_pos.xyz), ua.xyz, 1.0 / 1.33), 1.0); gl_Position = a_pos; }
