precision mediump float;
varying vec4 v;
uniform vec3 g;
uniform vec4 c;
uniform float a;
uniform float b;
uniform float k;
void main() { gl_FragColor = vec4(v.xyz * g * a * b, 1.0); }
