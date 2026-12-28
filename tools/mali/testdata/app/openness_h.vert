attribute vec4 p;
attribute vec3 n;
varying vec4 v;
varying vec3 w;
void main() { v = p; w = n; gl_Position = p; }
