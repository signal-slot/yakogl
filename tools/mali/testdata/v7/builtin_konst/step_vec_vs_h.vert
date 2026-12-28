attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(step(vec3(0.5), a_pos.xyz), 1.0); gl_Position = a_pos; }
