precision mediump float; varying highp vec4 vh;
mat2 z; float w;
void g(float x) { w = x; }
void f2() { z = mat2(1.00, 1.25, 1.50, 1.75); }
void main() { f2(); g(3.5); gl_FragColor = vec4(vec3(z[1], w), 1.0); }
