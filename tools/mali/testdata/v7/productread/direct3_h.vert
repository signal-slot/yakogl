attribute vec3 a;
varying vec3 fpos;
void main() { fpos = a; gl_Position = vec4(a.xy, 0.0, 1.0); }
