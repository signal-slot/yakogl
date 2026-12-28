attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = smoothstep(vec4(0.2), vec4(0.7), a_pos.wzyx); gl_Position = a_pos; }
