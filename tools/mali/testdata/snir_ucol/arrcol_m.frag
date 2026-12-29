precision mediump float;
varying vec4 v;
uniform mat4 k[2];
uniform int i;
void main() { gl_FragColor = k[1][i] * v; }
