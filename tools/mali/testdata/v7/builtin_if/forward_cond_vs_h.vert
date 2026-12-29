attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { if (dot(faceforward(a_pos.xyz, ua.xyz, ub.xyz), a_pos.xyz) > 0.0) { v_o = vec4(1.0); } else { v_o = vec4(a_pos.xyz, 0.0); } gl_Position = a_pos; }
