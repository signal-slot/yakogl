attribute vec4 dEQP_Position;
uniform vec4 u;
varying mediump vec4 v_color;
void main() { gl_Position = dEQP_Position; vec4 h = (u + dEQP_Position).yxwz; v_color = h.zywx.wzyx * 3.0; }
