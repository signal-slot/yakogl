precision mediump float; attribute highp vec4 a; attribute highp vec4 b; varying highp vec4 vo;
mat2 z; float w, k;
void f(float x) { k = b.y * 0.75; z = mat2(0.1, 0.2, 0.3, 0.4); w = x; }
void main() { f(b.x); vo = vec4(z[1], k, w); gl_Position = a; }
