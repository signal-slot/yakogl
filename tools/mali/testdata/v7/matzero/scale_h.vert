attribute vec4 p;
attribute vec4 q;
varying vec4 v;
void main() { v = q; gl_Position = p; }
