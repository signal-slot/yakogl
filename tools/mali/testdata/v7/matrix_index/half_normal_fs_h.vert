attribute vec4 a;
attribute vec4 b;
varying vec4 v;
varying mat3 vm;
void main() { v = a; vm = mat3(a.xyz, b.xyz, a.wzy); gl_Position = b; }
