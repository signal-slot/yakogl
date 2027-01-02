precision mediump float; varying highp vec4 vh;
mat2 z; float w, k;
void f(float x) { k = vh.y * 0.75; z = mat2(0.1, 0.2, 0.3, 0.4); w = x; }
void main() { f(vh.x); gl_FragColor = vec4(z[1], k, w); }
