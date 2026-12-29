attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(normalize(refract(a_pos.xyz, ua.xyz, ub.w)), 0.5); gl_Position = a_pos; }
