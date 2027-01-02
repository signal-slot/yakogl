precision mediump float; varying highp vec4 vh;
mat3 z;
void f() { z = mat3(0.1, 0.2, 0.3, 0.1, 0.1, 0.1, 0.2, 0.3, 0.4); }
void main() { f(); gl_FragColor = vec4(z[0] + z[1] + z[2], 1.0); }
