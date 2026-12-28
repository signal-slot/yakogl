attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(distance(a_pos.x + 0.25, 0.5)); gl_Position = a_pos; }
