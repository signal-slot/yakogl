precision mediump float;
uniform highp float k;
varying vec2 w;
void main() { gl_FragColor = vec4(k, w, k); }
