attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(refract(vec3(0.6, 0.8, 0.0), ua.xyz, a_pos.x), 1.0); gl_Position = a_pos; }
