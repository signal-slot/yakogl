attribute vec4 p;
varying vec4 v;
uniform mat4 k;
uniform int i;
void main() { v = k[i] * p.x; gl_Position = p + k[2 - i]; }
