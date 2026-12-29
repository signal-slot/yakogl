precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform float a;
void main() { gl_FragColor = clamp(v, vec4(0.0, 0.1, 0.2, 0.3), vec4(1.0, 0.9, 0.8, 0.7)); }
