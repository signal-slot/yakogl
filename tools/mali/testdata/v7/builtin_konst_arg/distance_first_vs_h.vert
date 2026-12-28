attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(distance(vec3(1.0), a_pos.xyz)); gl_Position = a_pos; }
