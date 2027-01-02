#version 300 es
precision highp float;
out highp vec4 o;
uniform highp float u[1];
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    r = vec4(u[n]);
    o = r;
}
