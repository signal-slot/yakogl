attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(distance(a_pos.xyz + vec3(0.5, 0.25, 0.0), vec3(1.0, 2.0, 3.0))); gl_Position = a_pos; }
