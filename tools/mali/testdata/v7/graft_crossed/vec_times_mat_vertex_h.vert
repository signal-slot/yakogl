attribute vec4 a;
attribute vec4 b;
varying vec4 v;
varying highp vec4 q;
uniform mat2 m2;
void main() { vec2 t = b.xy * m2; gl_Position = a; v = vec4(t, 0.0, 1.0); q = b; }
