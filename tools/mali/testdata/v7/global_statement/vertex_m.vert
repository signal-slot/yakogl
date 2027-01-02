precision mediump float; attribute highp vec4 a; attribute highp vec4 b; varying highp vec4 vo; mat2 z;
void f() { z = mat2(0.1, 0.2, 0.3, 0.4); }
void main() { f(); vo = vec4(z[0] + z[1], b.x * 0.5, 1.0); gl_Position = a; }
