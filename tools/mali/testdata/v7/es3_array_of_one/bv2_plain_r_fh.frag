#version 300 es
precision highp float;
out highp vec4 o;
uniform bvec2 u[1];
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    r = vec4(u[n].x?1.0:0.5,u[n].y?0.25:0.0,0.0,1.0);
    o = r;
}
