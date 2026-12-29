precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform float a;
void main() { gl_FragColor = clamp(v, 0.25, 0.75); }
