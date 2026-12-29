attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(step(a_pos.xyz.x, a_pos.xyz.x + ua.x)); gl_Position = a_pos; }
