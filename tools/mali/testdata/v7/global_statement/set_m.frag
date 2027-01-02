precision mediump float; varying highp vec4 vh;
mat2 z;
void f() { z = mat2(0.1, 0.2, 0.3, 0.4); }
void main() { f(); gl_FragColor = vec4(z[0] + z[1], 0.5, 1.0); }
