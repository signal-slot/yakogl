attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = mix(vec4(0.04), ua, a_pos.x); gl_Position = a_pos; }
