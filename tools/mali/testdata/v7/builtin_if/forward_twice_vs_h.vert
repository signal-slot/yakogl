attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(cross(faceforward(a_pos.xyz, ua.xyz, ub.xyz), faceforward(ua.xyz, a_pos.xyz, ub.xyz)), 0.5); gl_Position = a_pos; }
