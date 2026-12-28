attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(distance(a_pos.xy, vec2(0.5, 0.25))); gl_Position = a_pos; }
