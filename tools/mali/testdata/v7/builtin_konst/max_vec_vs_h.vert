attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(max(a_pos.xyz, vec3(0.25)), dot(a_pos.xyz, vec3(0.3))); gl_Position = a_pos; }
