#version 300 es
precision highp float;
out highp vec4 o;
uniform mediump float u[1];
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    for (int i = 0; i < 1; i++) { if (k > 0.5) r += vec4(u[i]); r += vec4(u[0]); }
    o = r;
}
