attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(pow(a_pos.xyz, vec3(1.0 / 2.2)), 1.0); gl_Position = a_pos; }
