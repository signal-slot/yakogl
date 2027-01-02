precision mediump float; varying highp vec4 vh;
mat2 z; float w, k;
float g(float x) { return x * 0.5; }
void f() { k = 0.25; z = mat2(0.1, 0.2, 0.3, 0.4); }
void main() { f(); w = g(vh.x); gl_FragColor = vec4(z[1], k, w); }
