attribute vec4 dEQP_Position;
const ivec4 j = ivec4(1, 2, 3, 4);
const ivec4 i = (j).wzxy;
const int g = 2;
bool f = true;
varying mediump vec4 v_color;

void main() { gl_Position = dEQP_Position; ivec4 h = (j * j + i).qtsp; f = h.zywx.q != g; v_color = vec4(f); }
