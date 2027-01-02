precision highp float; varying highp vec4 vh;
mat2 z; float k;
void f() { z = mat2(0.1, 0.2, 0.3, 0.4); k = vh.x * 0.25; }
void main() { f(); gl_FragColor = vec4(z[0], k, 1.0); }
