precision mediump float;
varying vec4 v;
uniform vec3 g;
uniform vec4 c;
uniform float a;
uniform float b;
uniform float k;
void main() { gl_FragColor = vec4(g * a * b * vec3(0.25), 1.0); }
