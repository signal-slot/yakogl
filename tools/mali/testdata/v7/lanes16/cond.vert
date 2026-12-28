attribute vec4 a_pos; attribute vec4 a_v; varying mediump vec4 v; varying highp vec4 h;
void main() { gl_Position = a_pos; v = a_v; h = a_v.wzyx; }
