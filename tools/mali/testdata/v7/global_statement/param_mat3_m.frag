precision mediump float; varying highp vec4 vh;
mat3 z; float w;
void f2(float x) { z = mat3(1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0); w = x; }
void main() { f2(3.5); gl_FragColor = vec4(z[1] + z[2] + w, 1.0); }
