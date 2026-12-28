attribute vec4 p;
attribute vec4 q;
varying vec4 a;
void main() { a = q; gl_Position = p; }
