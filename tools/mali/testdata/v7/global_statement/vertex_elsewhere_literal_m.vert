precision mediump float; attribute highp vec4 a; attribute highp vec4 b; varying highp vec4 vo;
mat2 z; float w, k;
float g(float x) { return x * 0.5; }
void f() { k = 0.25; z = mat2(0.1, 0.2, 0.3, 0.4); }
void main() { f(); w = g(b.x); vo = vec4(z[1], k, w); gl_Position = a; }
