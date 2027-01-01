precision mediump float;
uniform highp float k;
varying mediump vec2 w;
void main() { gl_FragColor = vec4(k, k, w); }
