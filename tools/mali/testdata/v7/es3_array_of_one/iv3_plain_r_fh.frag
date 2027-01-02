#version 300 es
precision highp float;
out highp vec4 o;
uniform highp ivec3 u[1];
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    r = vec4(vec3(u[n]),1.0);
    o = r;
}
