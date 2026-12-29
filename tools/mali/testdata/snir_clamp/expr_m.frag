precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform float a;
void main() { gl_FragColor = clamp(v * u, 0.1, 0.9) * a; }
