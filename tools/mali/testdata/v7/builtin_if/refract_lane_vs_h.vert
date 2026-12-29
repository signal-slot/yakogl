attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { float x = refract(a_pos.xyz, ua.xyz, ub.w).y; v_o = vec4(x); gl_Position = a_pos; }
