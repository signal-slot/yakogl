precision mediump float;
varying vec4 v;
uniform vec4 u;
uniform float a;
void main() { gl_FragColor = vec4(clamp(v.x + a, -1.0, 1.0)); }
