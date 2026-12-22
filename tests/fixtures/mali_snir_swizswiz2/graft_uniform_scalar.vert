attribute vec4 dEQP_Position;
uniform vec4 u;
varying mediump vec4 v_color;
void main() { gl_Position = dEQP_Position; vec4 h = (u * 2.0).wzyx; v_color = vec4(h.zywx.y + 1.0); }
