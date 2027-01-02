#version 300 es
precision highp float;
out highp vec4 o;
uniform highp mat2x3 u[1];
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    for (int i = 0; i < 1; i++) r += vec4(u[i]*w.xy,1.0);
    o = r;
}
