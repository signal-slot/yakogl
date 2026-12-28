attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(refract(a_pos.xyz + 1.0, ua.xyz, 0.5), 1.0); gl_Position = a_pos; }
